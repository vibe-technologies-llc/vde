# Architecture

What wins when two of these disagree:

1. **It stays up.** No fault in one part takes the desktop, or anyone's work, with it.
2. **It is right.** Colours are the ones meant, and frames are shown when they were meant to be.
3. **It is light and quick.**

What is described here and not built yet is marked *(open)*, and is in [`ROADMAP.md`](ROADMAP.md).

## Processes

```
vde-dm                root: checks passwords, starts sessions
  ├── vde-session         one for the login screen, as an account that can do nothing else
  │     ├── vde-compositor      vital, locked from its first picture to its last
  │     └── vde-greeter         vital: the login screen
  ├── vde-seats           answers other programs on the bus, as an account that can do nothing else; reads a finger for `vde-dm`
  └── vde-session         one for each login: holds the display's socket, supervises
        ├── vde-compositor      vital: screens, input, windows
        ├── vde-secrets         replaceable: the keyring
        ├── vde-wallpaper       replaceable
        ├── vde-panel           replaceable
        ├── vde-notifications   replaceable
        ├── vde-launcher        replaceable
        ├── vde-consent         replaceable
        ├── vde-lock            replaceable
        ├── vde-clipboard       replaceable
        ├── vde-phones          replaceable; opens no network socket until a device is paired or a code is shown
        ├── vde-portal          replaceable
        │     └── vde-hands         one for the on-screen keyboard and one for the click bar, each only while its setting is on
        └── vde-x11             replaceable; starts Xwayland once a program wants it

vde-editor, vde-files           applications like any other, as are vde-settings, vde-keyring, vde-disks, vde-space, vde-tasks, vde-view,
                                vde-calculator, vde-weather, vde-camera, vde-archive, vde-fetch, vde-fonts, vde-pdf and vde-terminal
vde-shot                        started for each picture of the screen, and to mark one
vde-cast                        started for each screen or window that a program is shown
vde-film                        started for each film of the screen
vde-askpass                     started by ssh, git or sudo -A for each thing they ask
vde-afar                        started by vde-files for each other computer, for as long as its folder is mounted
```

`vde-dm` is one way in. Any other display manager can begin `vde-session` too, and `vde-dm` begins any other desktop.

## Staying up

**Every part of the shell is a process and a Wayland client of its own.** None is a plugin, a thread or a
script inside the compositor, which is how one fault in a shell takes a whole desktop with it.

**`vde-session` keeps the rest alive** and does little else, so there is little in it to fail. It reaches
neither the GPU, nor Wayland, nor the toolkit.

- A *replaceable* part that fails is started again, for ever, waiting from 100 ms up to 30 s between
  tries. The others are not told.
- A *vital* part is started again too, until it fails five times in a minute. Then the session ends and
  the person is back at the login screen rather than before a black one.
- A part that ends with success meant to. When the compositor does, the person logged out.
- Which parts begin is read from the settings once, as the session begins (`[session] without`, `SessionPart` of `vde-config`, Settings → Startup apps). The compositor,
  the lock, the questions about rights and the portal are no such parts, so no word in the file turns them off, and the launcher begins where the panel does not, so that something
  opens apps. Settings that are broken, or are not read within two seconds, leave every part on.
- A part gets a pidfd, so nothing is polled for and no other process can be taken for it.

**The compositor can crash and applications live.**

- The session binds the Wayland socket and hands it to each compositor as standard input. The name in
  `WAYLAND_DISPLAY` stays good, and who connects in between waits in the socket's queue.
- The toolkit keeps an application's state apart from its connection: `App` holds the state, `view` makes the
  picture from it. When the connection is lost it connects anew and shows the same windows. Programs with Qt do the same,
  as the session asks them to.
- Where windows lay, in which order and how large is written down in the runtime folder half a second after they moved.
  The next compositor knows them again by the process and the title, and puts them there.
  Of an arranged one the way to it through its tree is written down too, and its leaf is held by a stand-in until it is back.
- A lost Vulkan device is built anew inside the process that lost it. When the graphics card is reset, the compositor opens it
  again, takes the last picture of every window anew from the memory that program gave it, and draws on; only where the card does
  not come back within five seconds does it end, and is started again, or goes on with the other cards if there are any. Then it tells every program of its card once more, as if it were another
  (`linux-dmabuf` feedback): programs of the toolkit open it anew and draw all they show, even those that had nothing new to show, and
  others may make new pictures by it. Fonts and measures stay as they were, so no text is laid out again. A program that does not
  handle a reset itself is not helped by this.
- **A frame that cannot be drawn is a missed frame.** Where the card has no memory left for it, or Vulkan fails in any other
  way but a lost device, the screen is kept, with what waits for its frame, and is tried again after 100 ms, then twice as long each
  time up to two seconds; the other screens go on. The tries after the first are drawn without blur, which takes the most memory, and
  so are the frames until five seconds have gone well. A screen that was built anew after a reset and could not get its own buffers
  asks for them again the same way. The compositor ends only when every lit screen has failed for half a minute without one frame,
  and never where memory is all that is missing: a compositor begun anew would need more of it.

**What runs out takes no window with it.** Where graphics memory is full, a file cannot be opened or a disk takes no more, each part
keeps what it showed last, lets go of what it can spare, tries again after 100 ms and then twice as long each time up to two seconds, and logs it once.
- **A program's picture that cannot be taken in leaves the last one in its window** (`Missed` and `room` in `graphics.rs`), and is taken as soon as there is
  room, also where the program draws nothing more. Memory for a picture of another size is had before the former is let go of. An import that failed
  for want of memory is not remembered as one the card cannot do. Spared are idle canvases of captures, the former pictures of windows that change their
  size, third images and pictures nobody draws now.
- **A program of the toolkit does not end over a frame** (`want.rs`): its sheets stay until larger ones are there, letters go on in the sheet
  there is, and `Stage` waits like the compositor does.
- **A card that has no memory for a commit keeps its screen lit**, as only another refusal is blamed on the mode or the screen.
- **A full table of files does not make the compositor spin**: its doors are left alone for as long as nobody can be let in.
- **What is written down is written beside and put in place whole**, so settings, sessions and the keyring stay what they were where the disk is full.
- **The person is told once** (`room.rs` of `vde-portal`), with who holds most of it and the way to make room: Task Manager where it is an app, Disk Usage where
  it is files. The notice is taken back once there is room. A quota is not seen in how much is free (systemd gives each person a share of `/dev/shm`), so the
  kernel's own messages are heard (`quotas.rs` of `vde-status`, which needs no rights), the compositor says when graphics memory is full (`vde_graphics_memory_v1`), and the file systems are looked at
  as the clock of the panel goes on, more often only while little is left.
- Our own pictures in shared memory lie in `memfd`, which is in no quota and no file system that fills up.
- **One app is closed before everything stands still** (`killed.rs` of `vde-portal`). `systemd-oomd` is asked to watch `app.slice`, where each app has a scope of its own
  and nothing of the desktop lies, as few distributions set that up. It acts once swap is nine tenths full or the apps stall four fifths of half a minute, and can be turned off
  (`session.closes-an-app-for-memory`). That is asked of the person's own systemd until the next login, which needs no rights. Whoever closed it, oomd or the kernel (the counts
  in `memory.events`), a notice names the app and opens it again. It waits two seconds to tell an app that is gone from one that only lost a part.

**A program finds its windows where they were**, after it was started again and after logging in again, where it asks by
`xdg-session-management-v1`. Place, size, desktop and how a window lay are kept under a name of 128 bits drawn by chance, which only
whoever was told it knows. They lie in `window-sessions` in the state folder of the person, for them alone, written by a thread of its
own; the least used make way beyond 256 sessions or 1024 windows, and a line that is broken is not read. A program started anew opens
on the desktop that is shown; one that is restored goes to its own. Two that ask under one name are one after the other, as the
protocol has it: the earlier one is told and does nothing more. Files, the editor, the settings and the keyring ask for it (`places.rs` of `vde-wayland`): each window
takes the first number that no other window of its program has, by a lock on a small file under `vde/windows` in the state folder, so a second one is never put
right over the first. One that hung over the edge of the screen when it was closed opens whole. How many windows each lay above is kept too, so that those a
program finds together within ten seconds lie on top of one another as before; one that is opened later comes to the front like any other. A window of the toolkit
that comes back to another compositor asks for its place again (`Reason::Recover`), so it is followed on from there.

**A screen that fails is one screen.** Where a card refuses what is to be shown on one, that one goes dark and
the others go on. A card that refuses to be cleared of what it showed before is drawn on all the same and asked a few times more, and
one that no longer says what it has shown is let go of and looked for anew.

**A page flip that is never told of does not leave a screen still.** Five seconds after a frame was done, without word that it was
shown, its screen is switched off and lit anew. The time counts from when the GPU is done with all the frame is made of: what was drawn,
the pointer on its plane, and a program's picture that is shown as it is. So a slow GPU is not blamed, and neither is a flip that lay
unread while the compositor stood still.
- **It is switched off first**, and not only told its mode again, which the kernel would take for one more frame. Only once that has
  succeeded does the card read none of the buffers, and only then do programs get back what they lent. Where it is refused, the
  buffers stay held and it is tried again after as long; those of a screen that is given up are held until the card is cleared.
- **The kernel names a flip only by its CRTC**, as `drm` hands no number of one's own through. So what a card still says of the old frame is
  heard after the screen went dark and before it is lit, when nobody waits for a flip and it counts for nothing.
- **The fourth loss within a minute of the last leaves the screen dark** until it is plugged in again or the settings change, counted
  together with refusals (`Failures`). Switching off and lighting block, and may themselves wait in the kernel for the lost
  flip, so a dead screen must not stop the others without end. A lost flip is no missed frame of `Trouble`: nothing failed to be
  drawn, so blur stays and the session does not end over it.
- In a window there is no such time (`A_FLIP_COMES_WITHIN` of `vde-nested`), as a hidden one is rightly never shown.

**What is plugged in is taken as it comes**: `Plugs` hears udev, and mice, keyboards, screens and cards are looked for
anew. A screen that only changed stays the same one to programs. Its windows go to a screen that is left and come back
with it, unless they were moved meanwhile, and the panel goes to the first screen there is. Where the last one goes,
as many do when they are switched off, everything stays where it was until one comes.

**A headset for virtual reality is lent and never drawn on** (`lending.rs` in `vde-kms`, `headsets.rs` in the compositor and in its `shell`). A
connector of which the kernel says `non-desktop` is no screen: it is offered over `wp_drm_lease_device_v1`, and the program that is lent it
draws on it by itself through a file of the kernel's, without the compositor in between.
- **It gets what no screen uses**: a CRTC that neither a lit screen nor another lease has, of those the one that the fewest connectors of screens
  reach, a primary plane that reaches as little else as can be, and a cursor plane only where it reaches that CRTC alone. Planes that lie over others
  stay with the screens. Where no CRTC is free the program is refused, as freeing one would mean to light a screen anew. Several headsets
  in one lease each get their own, or none is lent.
- **The kernel keeps the program out of the rest, and nothing but `Card` keeps the compositor out of what is lent.** So `Card` itself knows its
  leases: what is lent is not looked for, not cleared and given to no screen as long as it is, and nobody above it has to remember that. A screen
  that is plugged in while every CRTC is taken stays dark and is lit once the headset is given back; who wears one does not lose it to a cable.
- **A lease ends** when the program lets go of it or is gone, closes its file, of which the kernel tells by a `uevent` with `LEASE=1`, when the headset
  is unplugged, its card is gone, or the person takes the leave back. The compositor then revokes it, puts out what was lent with its colours and its
  pace, as the kernel would leave those as they are, and offers it again as a new connector. Such a `uevent` asks no cable what is on it.
- **Another console ends no lease.** The kernel refuses the program everything meanwhile and lets it go on afterwards, where it has to set the mode anew as
  the console may have put it out. Only what is free is withdrawn until the card is back, as nothing can be lent or taken back without it.
- **Each who asks gets a file of its own to look through**, opened anew, as two that share one would share the buffers in it. It must not
  steer the card, and whoever opens a card that nobody steers does. So it is opened only while the card is the compositor's, and looked at before it is
  handed over. A program that comes while another console has the card waits for it.

In a window (`vde-nested`) no headset is offered.

**A screen shows its own size as fast as it goes**, unless the settings name another mode, and one that a card refuses is
not asked for again. So is a mode in which a screen cannot be set up: another is tried, a few at most, and a screen for
which none is left is listed with the dark ones, where the settings still know it. Where no memory is left or the
graphics card was reset, the mode is not to blame and none is given up. A mode without a clock is never taken. Screens
stand in a row or where the settings put them, `stood` works it out, and the main one has the panel. The last pass
turns the picture for a screen that was turned. A screen that is off is lit all the same where no other is there.
`wlr-output-management-v1` tells programs of all this and lets them change it until the settings do.

**A dialog belongs to its window**, that of another program too, over `xdg-foreign-v2`. It opens over it, stays above it,
goes with it when it is put away, and the panel shows one button for both. Which window is used last and which lies above
are kept apart, so a window can be written in below its own dialog, unless the dialog has to be answered first. Then
the window behind is still told that it is active (`Desktop::looks_used`), so it does not change its colours. Dialogs and the prompts of the desktop
come forward in the same way in every style (`Case::Question`). A floating window that changes its own size keeps its top and the middle of its width, picture by picture (`StandsAbout`).
Every window of the toolkit has a name for that (`Post::name_of_the_window`), which it hands to the chooser of files it opens.

**`vde-portal` answers what other programs ask of a desktop**: files to choose, a program to open one with, pictures of
the screen, the wallpaper, what a program may do, and how the desktop looks. It stands behind
`xdg-desktop-portal` and draws nothing. Files are chosen in a `vde-files` of its own, asked over its standard input, so a
chooser that fails takes no other with it. It also tells D-Bus and systemd the display, for the programs they start,
unless another desktop is on the same bus. An `xdg-desktop-portal` that began before `vde-portal` offers neither films nor
pictures of the screen, so one that runs already is begun anew, even where systemd still knows the display from the login before. What a program asks for that the person has not allowed yet is put to them by
`vde-consent`, one question after the other. No key grants it, as one may be under way to a window when a question comes.
A picture offered as wallpaper has to be a regular file of at most 256 MiB, and is copied after the next question had its turn. It is asked about only where the
program wants it shown first, as `xdg-desktop-portal` has asked or knows the answer otherwise, and nobody but that portal is heard.

**A program in a sandbox notifies and begins with the session by `vde-portal` too.** Its notifications are shown by
`vde-notifications`, and the portal keeps its own names for them, a set for each program, so that none reaches those of
another. Reading what came along, posting and withdrawing are serialised for each program alone (up to
32 waiting posts and 64 withdraws, and at most 256 programs waiting at once), so a slow notice never holds up another
program's while a replace or withdraw stays behind the post before it. The shared table is locked only while it is read
or changed; signals that arrive while a post is in flight are held briefly in a bounded queue and applied as soon as the
post is recorded, so a press or a close is not lost. What is pressed goes back with the token, to the program or to the
action it offers over D-Bus. Which programs have a window is told as the compositor tells it. Stopping one that runs
without a window is only ever what was pressed, never what Escape says. Autostart is a file named after the program, and
one that the person wrote is left as it is.

**What was copied outlives its program**, and the compositor too: `vde-clipboard` reads it as soon as it is copied, gives it
again once nobody else does, and shows what was copied before for Super+V. Older clipboard tools speak `wlr-data-control-v1` beside `ext-data-control-v1`, both kept from sandboxes and silent while the session is locked. A program that was not given the clipboard at any time, such as IntelliJ, which takes this way wherever it sees it, has it while it is typed into, as it would have the usual one,
also where it copies over another connection than that of its window, as 1Password does: the process is what counts (`are_of_one_process`). What it copied itself it may see, replace and take back at any time, so that a password is gone from the clipboard when its manager says so. What a password manager marks as a secret is
never read, and files that were cut are not offered twice. All of it is held in memory alone but what is pinned, which lies
unencrypted in the state folder of the person, where nobody else can read it. A copied file is in the list at once; a few threads make its
small picture and put it in afterwards, so that one on a slow drive holds up nothing that is copied after it. What is chosen is pasted by the compositor:
once the overlay is gone it strikes the keys for the window below, as soon as that has answered a ping, since many programs
hear no key before they know that they are typed into.

**The list of what was copied opens where the pointer is**, always 372 by 520 (`layout.rs`), so that nothing about its place
hangs on what is in it: where there is no room it lies on the other side of the pointer. It is drawn by `vde-clipboard` itself, as it is like nothing the toolkit has.
What is pinned comes first and then what was copied, by the days of the person's own time zone (`days.rs`), with one row chosen
in all of them. Pictures are made small and round at their corners as they are copied, not as they are drawn. With larger text the whole
card is measured larger (`larger`, `measured_by`) rather than each of its lengths. One ground glides to the chosen row. Right opens the whole of it beside the list. A press
on one of the buttons that appear beside a row counts only once the pointer was over the row long enough to see them.
With what is copied the compositor says which program was typed into, over
`vde_copies_v1` and so to parts of the shell alone, and nothing where none was. A helper of VDE's own that has no window, as what
keeps a picture of the screen, is named by its program instead. Which program and when are held in memory,
and of what is pinned only when that was is written down. While Super has been held since Super+V, V is typed into the list
rather than closing it, and letting go of Super pastes what was walked to.

**A picture of the screen is taken before it is chosen from**, so what is about to vanish can still be taken: `vde-shot`
captures every screen as any program could, lays each picture over its own screen and cuts out what is dragged over or
the window that is clicked. What is dragged over may reach across screens (`screens.rs`). It is held in one desk of
pixels as fine as the densest screen's, laid out as the screens are (`zxdg_output_manager_v1`), and every screen's cover
draws its share of the one selection. While a button is held the pointer stays with the cover it was pressed on and is
told also off its edges, which a cover asks the toolkit for (`strokes_past_its_edges`). The picture is put together from
the screens the part touches, as dense as the densest of them, so a sparser screen's share is scaled up and a part of
one screen keeps that screen's own pixels. Where no screen is it stays clear, in PNG and WebP. The marks lie on one board
of the whole desk, made off the drawing thread once a part is chosen. Only the screens whose sight changes are told as
the pointer moves. Where the windows are only parts of the shell are told, and they hand it on. The picture is
a file and lies in the clipboard, which a process of its own keeps until something else is copied. Where a part of the shell began it
(`--stays`), `vde-shot` itself becomes that process, and it stays until the window that marks the picture is closed. That window is then still one
of VDE's helpers and copies even where the clipboard at any time is offered to nobody. A wait chosen in the
tool takes it off the screens, waits and captures them anew. The windows were told once, at its start, so after a wait
only parts are dragged. Of covers that one program lays over several screens and that all want the keys, the one
pressed last has them, and before any press the one under the pointer (`one_in_use_beside`), so a key is meant for the screen that
is looked at. The whole screen that a key takes is the one the pointer is on.

**A window that is clicked is taken at once and alone.** With the screens, `vde-shot` takes every window of which a part is seen
by itself (`alone.rs`, `picture_of`), over the pass it already holds: a thread each, so that all fall into about the same picture of the
compositor, and no more than half a second is waited for them once the screens are there. Such a picture has what is covered or off the screen, the
window's own menus and dialogs as far as they lie within its edges, and no shadow. Its round corners are clear in PNG and WebP and
white in JPEG. While a window is pointed at it is drawn whole in its place, dark below where it is see-through, so what is lit is what is taken. A click
with Shift marks it instead: then it lies above the others on the board, and what is drawn goes onto its own picture. A click marks while a film is
to be made, and the keys frame what the screen showed. A window whose picture did not come is cut out of the screen.

**What is open over the windows is pointed at like them.** `vde_windows_seen_v1` tells menus, bars and notices too, each in its place among the
windows (`seen_panels.rs` of the compositor): layer surfaces, popups and the menus of X11 programs, but no wallpaper. A notice is one card, and a bar is one however many
pieces it has. Such a panel is cut out of the picture of the screen, as it was seen with what is blurred behind it, along its rounded edge
and without its shadow (`shape.rs`). The edge is the one it told for its blur. Where a program tells none, or the scale is no whole number, so that what was told may be off by a pixel, the
surface is captured alone as well (`create_source_of_a_panel` of `vde_regions_v1`) and its edge is read from how opaque it is. So it is where
something lies over it, a notice over a menu, and what was covered is filled in from that picture. Pointing at a window
behind such a panel leaves the panel above it, dark like all that is not chosen; what a click takes is the window alone and whole. A menu of the
window itself is a part of that window while the window is pointed at, and its own while the menu is. What is recorded of a panel is its part of the screen.
An older client binds an older version and hears of windows alone.

**What is dragged over stays until it is taken.** `Taker` lies over every screen with the picture that was taken, and
all of them change one `Selection`. The frame can be moved and sized by its handles or the arrows, Shift sizing and Ctrl going ten at once. An arrow begins
one where there is none, a moved one leaps over where no screen is, and the page keys go through the windows. A mark is put down by M, shaped by the same
keys, kept by Enter and dropped by Escape (`steering.rs`). What is framed or marked is spoken, in the pixels of its own screen, by the screen whose keys
or button changed it last. What the editor marks with is there too, drawn by the same `Drawing`
on the same `Board`. The whole picture is drawn as it came and only the tiles that were marked lie over it, so nothing
has to be prepared before the first frame. The size stands whole on the screen of the area's left edge, the tools and what can be done with it on the one of its right edge (`screen_of_the_tools`). What Enter does, where the
file goes and what it is called, which tools are offered and whether any of this is wanted stands under `[pictures]`. The
colour, the line and the tool last taken of each group are written there too, by the tool itself, on a thread of its own.

**Everything lies at the area, each in a card of its own.** `placing.rs` gives the places: the size above, the tools beside (`bar::tools`, one
button for each group), what can be done below (`bar::answers`), and the options of the tool in the hand or of the chosen mark at its button (`bar::options`). Each goes inside the area where the
screen has no room beside it, and what can be done loses its words where they are too wide. `Element::Slab` of the toolkit is such a card, as wide as what lies in it. The size can be pressed: its leaf (`size.rs`) takes numbers, and a shape the area then keeps
as it is pulled. The editor shows the same options in one row, as it does not differ which of them the marks are made with. The loupe beside the pointer is
drawn from the pixels that were captured, the few around the pointer and no others. A list of a surface that covers a
screen is a popup handed to that surface by `get_popup` of `wlr-layer-shell`.

**What is marked stays a thing and never becomes paint.** The board holds the bare picture and a list of `Thing`s over it, each with
the brush and the points it was made of, so it can be picked up, moved, pulled by its ends, given another colour or taken away. A step
back is the list as it was. What is in the hand is taken out of the list and drawn on top, and only the tiles it touches are made anew.
Text is typed on the picture itself: `Element::Lettered` gives the keys and the input method to a field that the application draws. The application
says how a key changes it (`TypedBy`), as only it knows where its letters stand: the arrows, a click and what is marked go by them, line by line, as in a field.

**The pointer is captured apart from the screens**, so that it can be put into the picture or left out after it was taken. The line at the top has a
button for it, and P does the same, until a part is chosen; what was chosen is kept as `[pictures] pointer`. Where a compositor does not tell the pointer apart, that
setting says whether the screens are taken with it.

**While a picture waits it is counted down at the top of its screen** (`waiting.rs`), in a surface of its own that takes presses only where its card is and never the keys (`Station::Level`, which is a strip along the top for any program that is no part of the shell), so an open menu stays open and Escape ends nothing.
It goes 600 ms before the picture, so it is never on it, and "Capture now" leaves as long before. The wait is the clock's: where the surface cannot be shown the picture is still taken in time.
Pictures are kept as PNG, WebP without loss or JPEG, and copied as PNG always. The part taken last is offered again
where it was: `[pictures] last-part` names it as every screen it touched saw it, so it follows a screen that was moved,
and what is left of it is offered where one is gone.

**A color is picked from the same still pictures** (`vde-shot colour`, `cover.rs`), for a program that asks over the portal and for the person, from the
search, a tile of the quick settings or Super+Shift+C. The glass follows the pointer or the arrows, which go on over to the next screen, and the
wheel takes the mean of 3 by 3 or 5 by 5 pixels. What it finds is what the program painted, as night light, HDR and the profile of the
screen stay out of captures. Every screen is taken a second time in linear light that nothing clips (`light.rs`, half floats over `vde_film_colours_v1`), so a color past sRGB is told as
one and written exactly in OKLCH and `color(display-p3 …)`; hex, RGB and HSL give the nearest within sRGB, as does the portal. That picture stays in the memory the
compositor wrote, and only the pixels in the glass are read. Where it does not come within half a second, colors are told within sRGB. A window
that hides from screenshots is black in every capture, so what is black in the uppermost window there is no color but the name of that window (`hidden.rs`).

**What was picked is copied at once, and no window opens** (`picked.rs`). A bar where it was picked says so and unfolds to the formats, the contrast that WCAG asks for
and the last eight, which lie in `$XDG_RUNTIME_DIR/vde-colors` and go with the session. It lies over the desktop on a surface of its own as large as the
screen, so a click elsewhere puts it away, and another pick puts away the one before. The words are kept in the clipboard by a process that outlives the bar. What is
remembered in the settings is the format copied last and how many pixels are taken.

**A picture is marked at its own size, and what is seen is what is saved.** The editor (`vde-shot edit`) holds the
picture in tiles and draws the marks into them itself, so that the window only shows those very pixels and saving puts
them side by side. A stroke redraws the tiles it changes and no others. A step keeps what those tiles held before, never
as a picture that was shown, so that the screen's memory holds nothing of it. What is pixelated is replaced by the mean
of squares no smaller than a set size, and what is blurred by those means run smoothly into one another, so that nothing
finer than that is left in the file. The toolkit's `Canvas` is what shows it: it fits the picture, zooms it by Ctrl and
the wheel, and tells where it was drawn on in shares of the picture.

**A page of the settings may show one part at a time.** All its parts are written into one `Sheet`, from which the search of the settings and of the launcher take
their rows, so a setting is found whichever part is shown, and leads to it.

**The search of the settings builds no page for a key.** Its first letter writes every page into its `Sheet` once and keeps the rows with their words in small letters (`Finding`). Each
further key only compares words and copies the rows that are found. Anything else the app hears, a changed setting or a device that came, lets go of them, and the next picture is made of new
ones, so a row in the results always shows what is set. What only shows once it was asked for (sound, people, time zones) is asked for as the search begins.

**Settings are open once.** `vde-settings` holds a lock in `$XDG_RUNTIME_DIR` and listens at a socket beside it, one for each
session. Started again, it says there which page is wanted and hands over the token that lets a window come to the front,
and ends as soon as the first has heard it, before anything is loaded. `Started::as_the_only` of the toolkit does it for any program.

**What is wider than its place is scrolled sideways** (`Element::sideways`, and a value of a row that is cut with "…" until it is
scrolled): by a sideways wheel, a touchpad, a finger, Shift and the wheel, and a thin bar below it, gliding and coasting as up and down do. It
keeps its own order where the language runs from right to left, as a field and a text do.

**What is scrolled follows the hand at once.** A finger on a touchpad moves the page by just what it moved, and lifted it lets the page
run out. The notches of a wheel are glided over instead of jumped: the first part is gone in the very frame the notch came in, and
the rest within about a fifth of a second. It ends at once at the end of a page, and is as fast as the person has animations, or not at all.

**A program that hangs is noticed when it matters** (`shell/answering.rs`): once it is clicked, written to or asked to close it is pinged, at most
once a second, and nobody is looked at who owes no answer. One that says nothing for five seconds hangs until it does. Before that is believed it is
looked at once more, as its answer may lie unread, and the count begins anew where the compositor itself was late or the computer slept. A game has 30
seconds and a computer under pressure (`/proc/pressure`) gives 15. Three new pictures count as an answer. A process that is stopped or frozen is
"Paused" instead. X11 windows are asked by `_NET_WM_PING`, and those that do not speak it are taken to answer. A program is pinged too after 2048
movements of the pointer told to it, and after a second without an answer it is told of none, so that its socket never runs full and it is not cut off.

**A window that hangs is the compositor's own until it answers** (`shell/veiling.rs`). Once somebody tries to use it, a veil and, where it has none, a bar of
ours lie over its last picture. It is given neither pointer nor keys, its menus, its drag and its lock on the pointer end, and it is told no size: the
frame follows the hand alone, with the picture where it was, and the program hears the last size once it answers. One that fills the screen makes room for
the taskbar. To close it, or to press into it three times, tells the panel (`vde_unanswering_v1`), which puts the question through `vde-consent`. That
is a prompt that waits, hung at the window (`vde_asking_v1.hang`): it is drawn right above it, goes where it goes, has the keys only while
the window would, and is closed by the compositor as soon as the program answers.

**There is always a way out.** With logind in control the kernel no longer switches consoles, so the compositor
hears Ctrl+Alt+F1 to F12 itself, and Ctrl+Alt+Backspace ends the session. Alt+Tab and the Super key are heard
there too.

**Alt+Tab is led and drawn by the compositor** (`shell/switching.rs`, laid out by `shell/board.rs`, drawn by `titles/switcher.rs`). No other process has a part in it, so the list is whole in the first picture
after the press. The windows change only as the keys are let go. Meanwhile nobody is typed into: Tab held down goes on
and round, the arrows and the wheel lead through it, the mouse chooses what it is moved to, a click takes a window, its cross, Delete or the middle button closes one, Escape leaves. Alt+\` lists
only the windows of the program in front, and Alt+Escape sends the window in front behind all others without a list. A window that
closes leaves the list and the next one is chosen, one that opens joins it at its end. A window that waits for an answer to
its dialog is not in it, as the dialog stands for both (`Desktop::is_kept_waiting`). Windows are drawn small from the pictures they have, so none is copied and none is late, and rows that do not fit are neither laid out
nor drawn until they are chosen. The shapes of a tile are kept until something in it changes, and its icons are asked for as the window opens, so a further press draws two tiles anew. `vde_switching_v1`, over which
`vde-launcher` drew the list before, tells nothing any more.

**It can be tried in a window.** `cargo xtask nested` builds the compositor with its feature `nested`. Then `vde-nested` stands in for
`vde-kms`, `vde-seat` and the devices of `vde-input` (`outside.rs` picks one or the other), with the same names and the same
answers: every window is a screen, its frame is shown once the GPU is done with it, and what the desktop around says of when it was
seen is the flip. Of the pointer it says which window it is in and where in that picture, and no more: where the screen lies on the desk,
how it is scaled and turned and which other one it repeats only the compositor knows, so it makes the place on the desk of that, and
of a place on the desk the windows that show it. What is black around a repeated screen points to its nearest edge. Once a program
inside locks or confines the pointer, the real one is locked by the desktop around and only its movement is heard, and when it is let go
of it stands where the one inside does. That movement is told in pixels of the window's picture with the window it
came from, and the compositor turns and scales it as it does a place; what is not accelerated is only turned. All else is the compositor as it is. It is one more way to look, not a test of what only real screens do:
planes, tearing, HDR, consoles and the machine's own login stay with `vm-test`, which is run before a merge.

**It is used without a window.** `cargo xtask vm-try [scenario] [folder]` starts the same virtual machine without a window, reads lines such as `open vde-files`, `hold alt`,
`tap tab 1`, `move 960 540 200`, `click left 1`, `plug 1280x800`, `picture name` and `film name 20` from a file or from `-`, and keeps the pictures as PNG in the folder. The pointer is drawn into
them as a red cross, as it lies on a plane of its own. What the session says of its pace is in `/tmp/measures` there. So anything seen can be walked through by hand or by a script, without the desktop of the
machine it runs on.

**It is tried, not trusted.** `cargo xtask vm-test` runs a session in a virtual machine and kills every part in
turn. Parts of the shell and programs die alone. A dead compositor is replaced, the shell's parts are started
again and programs of the toolkit live on, but those that cannot connect anew are lost with it.
The second output of its card is plugged and unplugged by a viewer of QEMU and given the EDID of a headset through `debugfs`, so lending one is tried there
too, by a small program (`examples/headset.rs`).

**Nothing that draws or listens runs as root.** What needs more than the person may do is asked of services that
ask polkit, and `vde-consent` is where polkit asks the person: it shows what is wanted over every window, and hands the
password to polkit's own helper. It is a process of its own that opens nothing until it is asked. A question that does not come from polkit
itself is turned away unseen.

**The login screen asks the settings of the machine for no path.** `/etc/environment` may say `PATH=$PATH:…`, which nothing expands, so both the login screen and
a session are begun with the folders of the system in `PATH`, and the login screen with no others. Where `vde-dm` gives up all the same, `vde-dm-failed.service`
brings the text console to the front, and a restart of `vde-dm` by itself (`RestartMode=direct`) does not.

**A prompt leaves the rest of the desktop usable** (`vde_asking_v1.wait`, `App::waits_for_an_answer`, `shell/asking.rs`). It has the keys as it appears and
keeps them from windows that open by themselves, so that no password is typed into one. A press on a window, the taskbar, Alt+Tab or the overview turns the
keys to that window while the prompt stays above it; a press on the prompt takes them back, and it has them while no window is there to take them. What closes
a launcher leaves a prompt alone; only the lock closes it. That goes for a prompt of any program that covers the screen to ask, such as the one about a program that hangs: its surface is as large as the
screen, but takes the pointer only where its card lies (`Face::takes_input_at_its_cards`), by which the compositor also knows what is dragged by the bar and keeps it within the screen. What is chosen in the clipboard history is pasted into the prompt when that has the keys.
Files of the machine itself are read and changed by `vde-helper`, which `pkexec` starts once the person agreed and which
ends with the window that asked. It does what `vde-work` does for the window otherwise, and nothing else. It is started by
root without the settings of anybody, so the one who asks names their language as it starts, and what it says of a failure is in that one. A path is
settled once and then opened without following a link anywhere on it, so that nobody whose folder is worked in leads the
machine to a file of its own. Where something is put into a folder, taken out of it, deleted or given other rights or another owner, the walk
there follows a link only where root or the one who asked made it (`held.rs`), so that no link of another person leads it elsewhere. The folder
is then opened without following any and held open (`Spot`): what is made, moved or deleted in it is named from there, and a new file gets its owner
through the handle it was made with, so that a folder swapped for a link meanwhile leads nowhere. What the administrator throws away goes to the bin of the person who asked (`PKEXEC_UID`),
below the home named in `/etc/passwd` (or that drive's own bin), never to root's: its folders and notes are opened
without following links and given to that person, while the thrown-away file keeps its own owner and permissions.

**What belongs to the system or to another person is ended, paused and turned by an errand of its own** (`vde-helper system`, `vde-work`'s `system.rs`), with
its own action of polkit, which asks every time. It takes one errand and ends. It is typed and narrow: processes by their number and when they began, reached
through a pidfd as one's own are, with end, pause or go on; or the name of a service, checked to be one, with start, stop, restart, enable or disable, carried out by
`/usr/bin/systemctl`. No path and no text goes through it. It reaches neither the first process nor itself, and it does not stop what the desktop or the next
errand needs (D-Bus, polkit, logind, the login screen, the sessions of people).

**Printers of everybody and the jobs of others are steered by an errand of its own** (`vde-helper printing`, `vde-work`'s `printing.rs`), with its own action of
polkit, which asks every time. Settings tries without it first, and only what CUPS answers with `SignInNeeded` goes through it, as the very same `PrintingErrand`.

- **What it may**: add, remove and rename a printer, pause it and go on, let it take jobs or not, make it or one of its choices the usual one for everybody, and cancel, hold
  or release a job. One of these, and it ends.
- **What it may not**: it has no errand that writes a file, prints, looks around, starts a program or changes what one person chose for themselves. That stays with the page.
- **Every part is checked again there**, by the same `done_by` the page tries with: names of queues as CUPS takes them, texts of 255 bytes at most without control characters,
  a job by its number, an address only of `ipp`, `ipps` or `dnssd` in the one way `vde-printing` writes it (`Address::read`). What is malformed is refused before CUPS is spoken to. Whether a printer offers a
  choice only CUPS knows, so that is read first and refused before anything is changed.
- **It speaks to `/run/cups/cups.sock` alone, as root** (`Place::of_the_system`), whatever `CUPS_SERVER`, `HOME` or `USER` say. CUPS knows root by the socket, which the test in a
  container shows with its certificate out of reach.

**Fonts for everybody are installed and removed by an errand of its own** (`vde-helper fonts`, `vde-work`'s `fonts.rs`), with its own action of
polkit (`vde.helper.fonts`), which asks every time. It takes one batch of files to install or remove and ends.

- **What it may**: put font files into `/usr/local/share/fonts/<family>/`, replace one that lies there or keep both by the person's choice, and
  remove files of a family from there (removing the family's folder once empty).
- **What it may not**: no path comes from outside, no font is parsed as root (the full inspection already ran in `vde-faces`'s confined reader),
  and packaged fonts under `/usr/share` are never touched.
- **Every part is checked again there**: family and file names must be a single safe component (no `/`, `\`, `\0`, `..`, leading dot or control
  characters, at most 255 bytes), file names must end in `.ttf`, `.otf`, `.ttc` or `.otc`, counts and sizes are bounded to what `vde-faces` allows
  (at most 512 files, 64 MiB each, 128 MiB together), and the first bytes must match an SFNT or collection signature (`0x00010000`, `OTTO`, `true`,
  `typ1`, `ttcf`). File bytes arrive on stdin with a bounded 64-bit length prefix, never as a path the helper has to trust.
- **No link is followed**: the root, the family folder and the file are opened through `held.rs` (`Spot`, `openat2` with `NO_SYMLINKS` and `BENEATH`).
  Files are written to a temporary file beside the target, given `root:root` and `0644` (folders `0755`), and moved into place; an interrupted stream
  or write removes the temporary file and leaves nothing half there.
- **How programs learn of the new font**: no `fc-cache` runs as root, just as none runs for a person's own fonts. `/etc/fonts/fonts.conf` already lists
  `/usr/local/share/fonts`; `vde-text` and libfontconfig watch font directories by modification time, and `vde-fonts` reloads its library once the
  errand finishes so new fonts appear at once without a restart.

**The DPI, report rate and battery of a mouse are read and set by an errand of their own** (`vde-helper mice`, `vde-work`'s `mice.rs`, over `vde-mice`), because a wireless
receiver's `hidraw` node carries any paired keyboard as well, so the session never opens it.

- **What is spoken**: makers live in modules of their own behind `Maker` in `vde-mice`, keeping Logitech's HID++ path unchanged, all over `/dev/hidraw*` without `unsafe` or C libraries (`allblue-pal` 0.4.5 provides safe Linux `HIDIOCSFEATURE` / `HIDIOCGFEATURE` wrappers on the verified `OwnedFd`):
  - **Logitech** (`hidpp.rs`): HID++ 2.0 and later, discovered by `IRoot` (`0x0000`), over cable, Bluetooth and Unifying, Bolt and Lightspeed receivers by slot (`1` to `6`, `0xff` when direct). Reads device identity (`0x0003`), name and kind (`0x0005`), adjustable DPI (`0x2201` and extended `0x2202`, discrete lists and stepped ranges), report rate (`0x8060` 1 to 8 ms and `0x8061` 125 to 8000 Hz), all three batteries (`0x1000` status, `0x1001` voltage, `0x1004` unified) and onboard profile mode (`0x8100`). Every wait has a deadline, replies are matched by device index, feature, function and rotating software id (`1` to `15`), unsolicited and late reports are passed over up to a hard cap, values are checked against what the mouse itself reports, and every write is read back to confirm. A mouse whose `0x8100` mode is onboard is reported as holding its own profile and refuses host writes until explicitly switched to host control; live writes target volatile RAM (`WriteTarget::Volatile`, `Confirmation::Confirmed`).
  - **Razer** (`razer.rs`, from OpenRazer after 3.12.1, commit `d2ef6275b0a4b8accc30df10993dd0c2ed7f26dd`, `driver/razercommon.h`, `driver/razercommon.c`, `driver/razerchromacommon.c`, `driver/razermouse_driver.h`, `driver/razermouse_driver.c`, `daemon/openrazer_daemon/hardware/mouse.py`): 90-byte feature reports (with leading report id `0x00`) with XOR checksum over bytes `2..88`, targeting each listed model's exact USB interface (`0` on Generic Desktop mouse or `3` on vendor page `0xff00`) and transaction id (`0x1f`, `0x3f`, `0xff`, `0x08`). Reads serial (`0x00/0x82`), DPI XY (`0x04/0x85`), DPI stages (`0x04/0x86`, up to 5 stages), polling rate v1 (`0x00/0x85`, 125/500/1000 Hz) and v2 (`0x00/0xc0`, 125 to 8000 Hz) and battery/charging (`0x07/0x80`, `0x07/0x84`). Writes DPI (`0x04/0x05`), DPI stages (`0x04/0x06`) and polling rate (`0x00/0x05`, `0x00/0x40` dual `0x00`/`0x01`), always reading back to confirm (`Confirmation::Confirmed`). Because OpenRazer writes DPI to `VARSTORE` (`0x01`), models carry `DpiStorage::DeviceMemoryOnly` and `WriteTarget::DeviceMemory`.
  - **SteelSeries** (`steelseries.rs`, from libratbag after 0.18, commit `f77322f9c8fa3d6ef27685628a5bed8080954ac9`, `src/driver-steelseries.c` and `data/devices/steelseries-*.device`): 32-byte (v1, v4 rate) and 64-byte (v2, v3, v4 DPI) unnumbered output reports across protocols v1 to v4 (Kinzu V2/V2 Pro/V3, Rival 100/105, Rival, Sensei Raw, Rival 310, Sensei 310, Rival 600, Rival 650 Wireless), 2 DPI steps and 125/250/500/1000 Hz. Never sends flash save (`0x09`/`0x59`), so writes stay in volatile RAM (`DpiStorage::Host`, `WriteTarget::Volatile`). Protocol v2 reads and confirms DPI via `0x92` (`Confirmation::Confirmed`); v1, v3 and v4 DPI and all report rates cannot be read back from the device and are explicitly reported with `current_known = false` and `Confirmation::Unconfirmed`. No battery command is documented in libratbag.
  - **Glorious and Sinowealth** (`sinowealth.rs`, from libratbag after 0.18, commit `f77322f9c8fa3d6ef27685628a5bed8080954ac9`, `src/driver-sinowealth.c` and `data/devices/{glorious,sinowealth}-*.device`): feature reports `0x05` (6-byte commands) and `0x04`/`0x06` (520-byte config report) on interface `1` with vendor usage page `0xff00`, matching listed `(vendor, product)` pairs and verifying the 4-byte firmware version (`0x01`) and sensor id (`PMW3360`, `PMW3212`, `PAW3325`, `PMW3327`, `PMW3389`) before touching anything. Reads the active profile's config block, modifies only DPI slots, active slot and report rate while preserving all RGB, LOD and unknown bytes untouched, writes back and confirms by re-reading (`DpiStorage::DeviceMemoryOnly`, `WriteTarget::DeviceMemory`, `Confirmation::Confirmed`).
  - **Roccat** (`roccat.rs`, from libratbag after 0.18, commit `f77322f9c8fa3d6ef27685628a5bed8080954ac9`, `src/driver-roccat.c`, `src/driver-roccat-kone-pure.c`, `src/driver-roccat-kone-emp.c` and `data/devices/roccat-*.device`): feature reports `4` (control/ready), `5` (active profile), and `6` (settings: 43 bytes with 16-bit additive checksum on Kone XTD, 31 bytes without checksum on Kone Pure, 41 bytes with checksum on Kone EMP) on interface `0` with vendor page `0xff00`. Modifies only DPI slots, active step and report rate in the active profile while preserving lights and sensitivity, polls ready status (`0x01` ok, `0x02` refused, `0x03` busy) with a retry cap and deadline, and confirms every write by reading back (`DpiStorage::DeviceMemoryOnly`, `WriteTarget::DeviceMemory`, `Confirmation::Confirmed`).
- **What is not spoken**: nothing is guessed at a device. Only Logitech HID++ (`0x046d`, usage page `0xff00` long reports) and models explicitly listed in the Razer, SteelSeries, Sinowealth/Glorious and Roccat tables with matching interface and descriptor are ever opened; any unlisted product id or unknown vendor is read from sysfs alone and reported as unsupported without receiving a single byte. **Corsair** (`0x1b1c`) is left unsupported because neither libratbag nor OpenRazer documents its mouse protocol and Corsair publishes no official HID specification for its legacy NXP or Bragi mouse protocols. Firmware, pairing, lights, buttons, profiles and macros are never touched; no such commands exist in `vde-mice`.
- **How the node is opened**: the errand accepts only `hidraw<digits>` and a valid slot, looks up the node anew under `/sys/class/hidraw`, checks vendor, product, interface, usage page and device kind (refusing keyboards both by descriptor and by HID++ device type), opens `/dev/<node>` with `openat2` (`RESOLVE_NO_SYMLINKS | RESOLVE_BENEATH`), checks `fstat` for a character device with the matching `major:minor`, passes no raw HID report in either direction and prints nothing beside its typed postcard answer.
- **Who may, and why**: `vde.helper.mice` in `packaging/vde.policy` sets `allow_any=no`, `allow_inactive=no` and `allow_active=yes`. Changing DPI or report rate affects only
  the pointing device of the active seat and never exposes keystrokes, system files or another person's session, while `no` for inactive and remote sessions keeps other seats
  and remote users out and guarantees that restoring saved settings never prompts for a password on its own.
- **What is kept and put back**: `[mice."<stable-id>"]` in `vde-config` keeps `dpi`, `steps`, `active-step` and `report-rate` keyed by HID++ `unit_id`, serial (including Razer's queried serial), or `vendor:product` fallback, with bad values falling back one by one and nothing written while usual. `vde-portal` (`mice.rs`) watches `hidraw` uevents and puts saved values back on session start and when a mouse comes back, skipping any mouse in onboard mode, doing nothing when `[mice]` is empty and never retrying in a loop. For `DpiStorage::DeviceMemoryOnly` mice, `vde-portal` writes only when the value differs from what the mouse reports or—where unreadable—from the last written value persisted atomically in `$XDG_STATE_HOME/vde/mice-written.state`, so flash memory is never rewritten across hotplugs or portal restarts.
- **Not tried on a real mouse**: this was built in a virtual machine without real Logitech, Razer, SteelSeries, Glorious/Sinowealth or Roccat hardware; all protocol exchanges, receivers, batteries, lasting-memory guards, hostile devices and sandboxed helper refusals are proved against byte-exact stand-ins and have not yet been tried against physical mice.

**How the machine itself is guarded is read by anybody and changed by an errand of its own** (Settings → System security, `vde-helper system-security`, `vde-work`'s
`guarding`), with its own action of polkit, which asks every time. Reading takes no right: Secure Boot, lockdown, modules, weaknesses of the processor, IOMMU and
whether memory is emptied come from `/sys`, `/proc` and how the kernel was built. The errand takes a setting out of a fixed list and one of its known values, and the helper
looks both up again. It writes `/etc/sysctl.d/90-vde.conf` alone, whole or not at all, then tells the kernel, and where the kernel refuses a value the file is put
back. Files are weighed as `systemd-sysctl` does it: by name over all folders, the last one wins, and a name without a star goes before one with it. So ours wins over what
distributions ship, and where a later file says otherwise the page names it and nothing is written. What held before is noted in our file, and is given back where no other file
says a value. Settings of each network are written for `all`, `default` and every one there is, and the weakest of them is what the page shows. `kexec` and BPF cannot be opened
again before a restart, which the page says. Who else may trace, user namespaces and `kexec` are asked about first, as they stop programs or cannot be taken back.

**Lockdown of the kernel is turned on by a unit of systemd, so neither the initramfs nor a boot loader is touched** (`guarding/lockdown.rs`, `guarding/unit.rs`). The errand
carries one of three levels and nothing else. The helper writes `/etc/systemd/system/vde-lockdown.service`, whose text is fixed for each level and whose first line says that it
is ours, hangs it into `sysinit.target.wants` and then tells the kernel, in that order: the kernel can be raised but never lowered, so what can fail and be taken back comes first. If the kernel
refuses, the unit is put back as it was. The symlink is made by hand, the same one `systemctl enable` makes, so that it is taken back together with the file and needs no systemd that
answers; the unit has an `[Install]` all the same, so that `systemctl disable` works. A file or symlink of that name that is not ours, a masked unit too, is never written over.
Lowering takes the unit away or writes the lower level, and holds from the next start. `/run/vde/lockdown-lowered` remembers until then that the level in force came from us.

- **Where it stands.** `DefaultDependencies=no`, before `systemd-modules-load`, `systemd-udevd`, its trigger and `local-fs-pre.target`, and after nothing, so it can close no circle. systemd
  mounts securityfs itself before the first unit. `tee` writes the level from `StandardInputText=`, so there is no shell, and `grep` in `ExecCondition=` skips the unit where the kernel holds that
  level or a higher one. It is wanted and not required, a failed write counts as none, and after ten seconds it is given up: it never holds up the start.
- **What it does not hold.** The initramfs, and what systemd begins in the same moment. Lockdown looks at a module only while it is loaded, so those loaded before stay. Raised at once, it leaves
  an unsigned driver working until the restart. At the next start the unit comes before modules of DKMS that lie on the disk, and they are refused, while those in the initramfs still load.
  Which of the two a driver is cannot be told from outside, so the question says "probably".
- **What is asked first.** Modules the kernel marks with `E` in `/sys/module/*/taint` bear no signature or one it does not trust, and are named. Hibernation is named where logind offers it. A
  graphics driver among them, found by the cards of DRM and the PCI devices that draw, has a question of its own. It is asked about and not refused, as it may lie in the initramfs or drive
  only the second card, and the way back is in the question.
- **Who set it.** `lockdown=` on the command line, the kernel's build, or Secure Boot where the kernel was built to follow it. Nothing below that level is offered. A level nobody explains is told as
  set by something else. Kernels may show the file although `lsm=` leaves lockdown out; then nothing is enforced, and the page calls it not supported.
- **The way back.** If the computer no longer starts as wished, add `vde.lockdown=off` to the kernel's command line in the boot menu (in GRUB: `e`, the line that begins with `linux`, Ctrl+X). It skips
  the unit for that start, the page says so, and Off takes it away for good. Where there is no boot menu, delete `/etc/systemd/system/sysinit.target.wants/vde-lockdown.service` from another system.

**A program that holds a secret is closed to the others.** Once a password is typed into a program of the toolkit, or it
holds the line to `vde-helper`, the kernel lets no other program of the same person read its memory or take its files.

**`vde-keyring` shows what `vde-secrets` keeps, and holds no more of it than is seen.** It asks for a value only to show or
copy it and drops it once it is hidden, something else is chosen, its details go out of sight, the window loses the keys or the keyring locks. A shown one is
written letter by letter, as what measures and draws text remembers the words it was given: so those hold single letters and never the whole. What it
copies is marked as a secret, which the clipboard history never takes in, and taken back after half a minute, counted down beside the item or, where that is out of sight, at the foot of the page. The service knows VDE's own by their program file, which it
can read only of a process that may be dumped, so this window closes itself to the others once the service has answered it,
not before. Its list builds only the rows in sight (`Element::Many` for each group), with the one in hand as an element of its own, so that the keys find it however far
it lies. Where there is no room for the details beside the list they are a page of their own. What is removed is held back in the window while Undo is offered, and carried out when it closes or locks.

**Shares of the network are folders like any other.** `vde-shares` finds computers over mDNS (`_smb._tcp`, `_nfs._tcp`
and `_sftp-ssh._tcp`, combining a computer that offers more than one into a single entry), lists what they share and
tries the door without any right over the machine; only then does `vde-helper`, started for that one errand, have the
kernel mount the share below `/run/vde/shares/<uid>`, with `nosuid`, `nodev` and `soft`. The folders down to it belong to root and
nobody else may write there, or a person could put a link in place of one and have root mount or unmount elsewhere. They are opened
one by one with `O_NOFOLLOW`. The files of SMB are shown as that person's alone; over NFS the server goes by the number of whoever
asks, also for other people of this computer. Every program sees the files, and the file manager needs no second way to copy them.
A computer of Windows tells nothing over mDNS. It is asked for by WS-Discovery (`discovery.rs`), only once somebody is about to
connect and for a few seconds, with a message that says nothing of this computer, and its name is asked for at the address it
answered from and no other. What it sends is read by a small reader of our own (`envelope.rs`) that takes only so much.
A password is kept only where the person ticked that, in the keyring over `org.freedesktop.secrets` and its sealed line
(`keyring.rs` of `vde-shares`), and only once it proved right. It is tried where a guest is turned away, and forgotten once
the computer says it is wrong.
A guest knocks only where no name was said: one that was typed, or stands before the address, is tried as it is, with no password
too. The kernel takes one address for a mount, so of a computer with several `vde-helper` asks each in turn and gives the kernel the first that answers.
**Shares over NFS need no `nfs-utils` (`mount.nfs`).** Addresses typed as `nfs://host/path` or `host:/path` connect without
discovery. To list exports, `vde-shares` speaks ONC RPC and XDR itself (`rpc.rs`, `nfs.rs`) with strict bounds on lengths,
fragment counts, item counts, control characters and total wait time: it asks `rpcbind` on port 111 (or tries port 20048
directly) and calls MOUNT `EXPORT` for v3, or sends an NFSv4 `COMPOUND` (`PUTROOTFH` and `READDIR`) on port 2049, offering
`/` when a server answers NFSv4 `NULL` without allowing an unprivileged root listing. `vde-helper` checks host, export path,
ports and version anew (refusing commas, whitespace, control characters and `..`), mounts straight through `fsopen`, `fsconfig`,
`fsmount` and `move_mount` with `sec=sys`, `soft`, `timeo=50` and `retrans=2` (trying NFSv4.2 down to 4.0 with `clientaddr`,
then v3 with `nolock`, `mountproto`, `mountvers=3` and `mountaddr`), and unmounts only what lies directly below that person's
folder. Kerberos is not supported and is refused in plain words. Because `AUTH_SYS` goes by numeric user IDs on the server,
Files checks write access on the folder it reads and shows a plain note comparing the server's owner ID to the user's own
whenever an NFS folder cannot be written to or opened.
**Another computer over SSH is a folder too** (`vde-afar`). It is the `ssh` of the system that connects, started with the
subsystem `sftp`, so the person's keys, configuration, agent and known hosts count, and what `ssh` asks goes to `vde-askpass`:
VDE has no SSH and no cryptography of its own. Who, where and which port are refused unless they are plain names, and stand
behind `-l`, `-p` and `--`. A changed host key is refused even where the configuration would pass it. `vde-afar` speaks SFTP
version 3 over the pipes and serves the whole of the other computer through FUSE below `$XDG_RUNTIME_DIR/vde/afar`, mounted by
`fusermount3` without root, with nothing on it trusted as a program of root or a device. It is begun in a scope of its own, so
logging out ends it, and what a crash left mounted is cleared away before the next one is made.
The other computer is not trusted: names that are ways are left out of what it lists, lengths and numbers it tells are
bounded, and a link is handed to the kernel only as some steps up, no further than the top of the mount, and then down
through names, so none leads to a file of this computer (`names.rs`). Many requests are on the way at once: what is read in
order is asked for ahead, what is written is sent without waiting and a failure told at the latest when the file is closed, and
a folder is listed with what each thing in it is. Where the line breaks, all that waits ends with an error, the next use
connects once more if `ssh` needs nobody for it, and otherwise Files offers to connect again. While `ssh` asks, its window takes the
keys, which closes the card of Files: `Desk::is_taken_away` tells that from a person who closed it, so it goes on without the card.
A paired Android phone is mounted the same way (`phone.rs` of `vde-afar`): instead of spawning `ssh`, `vde-afar` asks
`vde-phones` for a stream (`OpenFiles`), receives the computer's end as a file descriptor over the control socket by
`SCM_RIGHTS` (through `rustix`, with no `unsafe`), and speaks the same SFTP version 3 over it with the same FUSE tree,
bounds and read-ahead. When the phone sleeps or leaves the network, waiting requests fail within a few seconds without
hanging Files, the mount stays in place, and the next access dials a fresh stream once the phone is near again; if the
phone is forgotten, `vde-afar` exits and unmounts cleanly. In Files, each paired phone stands in the sidebar beside other
computers with a phone icon, greyed while away or while file browsing is switched off in the app, and shows free space
for the opened root via `statvfs@openssh.com`.
SFTP tells of no change, so a window that comes to the front, with the keys and not hidden, reads the shown
folder of another computer again, and while it stays there asks every ten seconds when the folder was changed, and no more
(`glancing.rs`). What is added, taken away or renamed appears by that; a file that only grew shows it when the window is come back to.
**A share over SMB tells of changes itself** (`noticed.rs` of `vde-shares`): the kernel passes none on, so while its folder is seen and
the window in use Files listens over a line of its own, as the guest or with the password kept in the keyring, and never asks for one
or has the keyring opened for it. A share that turned this line away is not tried again while Files runs, so that no account is
locked by it. Beside the notices the folder is asked once a minute when it was changed, as some servers tell only of what came
through them. Where there is no password, no notice or no SMB (NFS), it is asked every ten seconds like a folder over SSH.
Of a picture that lies far away, on a share or through FUSE, the preview is the small one a camera wrote into the JPEG, read
from its head, or from where the head says a larger one lies (MPF). It is taken only where it has the shape of the picture, which one
left over from before a crop has not, and is large enough for the size shown. Black bars that fit it into another shape are cut
off first. A small one that carries no profile of its own is in the colours of the large one, whose profile the head holds, and
is brought into sRGB by it. Otherwise the preview is made of
the whole picture, and only up to 4 MiB of it. Either is turned as the camera was held.

**A raw file of a camera is shown by a picture it carries** (`raw.rs` of `vde-picture`), never developed. The directories of
TIFF-like files and the notes of their makers, the boxes of a CR3 and the head of a RAF say where JPEGs lie, and no more is read
than leads to the one taken: for a preview the smallest that is large enough, to look at the largest. The walk and the decoding
are made in the process that may open nothing. Such a file is never written to, and a TIFF picture that no sensor wrote is not
taken for one. What the camera wrote is told (`shot.rs`) from its own directories, or the `CMT1` and `CMT2` boxes of a CR3, and
what they leave unsaid from the head of the largest picture it carries.

**On a drive of the machine the small picture a camera wrote is there first**, however small, and the whole one is drawn after
it. That second drawing has a queue and hands of its own (`pictures.rs` of `vde-files`), so that it holds up no first picture, and
is asked for only while the small one is still seen, so that what is scrolled past is never decoded whole.

**What hangs holds up only itself.** Previews and counts are queued apart for each filesystem (`apart.rs` of `vde-files`), each
with threads of its own, three for previews and one for counts, so a share that stops answering keeps those waiting and no
others, and none are added while it does. Which filesystem a path is on is looked up in `/proc/self/mountinfo` (`Mounts` of
`vde-work`), with links followed only where the disk is the machine's own, so that the share is asked nothing. What waits and is
no longer shown is dropped. Reading a folder that has a share mounted right inside it asks nothing of that one either: it is
shown as a folder, without its date, owner and rights.

**The bins of all drives are one.** Where the bin of the person is read, that of every mounted drive is read with it,
as the trash specification lays them out (`bin.rs` of `vde-work`), and what lies on one is listed by its whole path, so that it is
put back, deleted and emptied like the rest. What no bin takes is judged by where it lies and not by the folder that is shown: on a
share it is offered to be deleted, on this computer the administrator is offered. None of them is reached through a link, and a note on a drive can name no place off
that drive. Shares and FUSE drives are each asked by a thread of their own: what none of them says for a second is not waited for, and one that
never answers is left alone after four tries. A subvolume that is not mounted by itself has a bin that no list of mounts tells of, so its
folder is written to `bins` in the state folder when something is put there.

**What a browser lets go over Files is kept as a file.** A drag that names no file is read whole only by a window that asked for it
(`keeps_what_is_brought`, `gift.rs` of `vde-wayland`): the bytes of a picture, the address, the title and the name. Files calls a picture by the
name it came with and ends it as what its first bytes say it is, and writes a link as a `.desktop` file of the type `Link` (`keeping.rs`), which
opens only pages and letters. Nothing is fetched from the network.

**A program in a sandbox is offered less.** What runs a sandbox, such as Flatpak, opens a door of its own for it by
`security-context-v1`. Who comes in there is not even told of what takes pictures of the screen, lists windows, reads the
clipboard unasked, lays itself over the desktop, locks it or arranges the screens and desktops. It asks `vde-portal`,
which asks the person. What else is kept from whom is under [Security](#security).

**What a program hands over is never trusted.** Its shared memory is read, not mapped, so memory it takes back
is an error and no fault. A program that breaks the protocol is cut off alone.

**A picture is shown when its program wants it**: one that follows a beat (`fifo-v1`) waits until the one before it was
taken onto a screen, and one with a time (`commit-timing-v1`) until a frame would be shown no earlier than that time, give
or take the half millisecond by which stamps jitter. With variable refresh the next frame is shown as soon as it can be
drawn, so the picture is looked at again that long before its time. No picture is held for
longer than a fifth of a second by a screen that shows nothing.

**A screen that shows a surface gives its beat** (`shell/beating.rs`): of those it is on, one that is lit and not filled by
something else, the fastest, and of two alike the one it came to first. Its frame callbacks, presentation feedback and what
follows a beat are answered by that screen alone, which is drawn anew when it takes this over from another. Under something of
its own window that fills a screen, as below a film on a surface of its own, it keeps that screen's beat. Where no screen is
left, as for what is put away, on another desktop, below another window that fills the screen or on dark screens only, none
paces it. A window that is filmed alone then has its beat from the film, 60 times a second, as the compositor is not told the
film's own rate, and each picture it hands over counts as new for the film without spoiling a screen. One that lies on dark
screens only has none, as nothing takes its picture there. Its presentation
feedback is discarded. Nothing is woken for this unless something waits, and nothing while the session is locked.

**Screens go dark once nobody is here**, unless a window that can be seen asks that they stay lit, or a program that is
still there asked `vde-portal` for it, over its portal or as of a screen saver. A locked session heeds neither. Programs
outside a sandbox may also darken or wake single screens over `wlr-output-power-management-v1`, even while locked. Nothing is drawn
meanwhile, and the first key or move lights them again.

**Power is watched over D-Bus without polling.** `vde-portal` listens to UPower and logind, warns once when a draining battery
reaches 15 % and with a staying notice at 5 % until it charges again, and sleeps or hibernates before it is empty. Where a lid is
present it holds logind's `handle-lid-switch` lock until it ends, and does nothing on close while another screen is connected unless
asked otherwise. Idle sleep uses `ext-idle-notify-v1` with separate times on battery and on power, and respects programs that keep the
machine awake. `vde-portal` also tells the compositor whether the computer runs on battery over `vde_shell_v1::on_battery`, so the
compositor darkens screens after `[rest] darkens-after-on-battery` when unplugged (or `[rest] darkens-after` where unset), giving at
least ten seconds of grace when power changes while the screens are lit. Power profiles from `power-profiles-daemon` (or tuned's compatible name) are read and switched by `vde-status`, and
shown in the settings and the panel only where the service is there.

**The parts of the shell have places of their own**, asked for over `vde-shell-v1`: the wallpaper below every
window, panels above them, notifications in a corner, overlays on top. A maximized window leaves a panel free, and one that fills the screen
covers it, on its own screen alone and only until something is opened from the panel: then the panel and what it opened lie above the window, and
both slide away again with it. An overlay is given the keys, and notices have them only while they
ask with `take_keys`, for an answer typed into a card, until a window is clicked. A part that names no
output has none of its own: the panel and notices keep to the first screen, and an overlay comes where the pointer is and
moves when that screen goes. One that names an output stays on it and is closed with it. A wallpaper
ends with its screen, and one is there for every screen that comes.

**The panel is told of windows, not shown them**: over `vde-shell-v1` it hears their titles, their programs and which
is typed into, and may bring one up or put it away. A minimized window is kept as it was, and its program is asked
for no more pictures until it is back.
A window that wants to the front and has no token for it, or rings the bell, is marked there until it is looked at. So is one that
opens by itself, without a token and from another program, while somebody types: it waits behind the window that is typed into (`window_it_would_interrupt`). The panel
also hears which program keeps the screens lit.

**Small pictures of windows are drawn by the compositor, never handed over.** A surface of the shell says where on itself each window
is to be seen (`vde_miniatures_v1`), taken up with its next commit, and the compositor draws the window there from the buffers it
holds already: nothing is captured, copied or asked for again, and they come, glide and go with the popup they lie on. They are no
part of the surface to the pointer or to a capture of the window, and none is drawn while the session is locked. A screen with such
a surface is drawn anew when a window seen on it draws, and one that no screen paces otherwise is asked for a picture twice a second.

**A window lies in one of five ways**: where it was put, as a `Tile` of half or a quarter of what is free, arranged among the others,
maximized, or over the whole screen. It keeps the place it was put at through all of them. Dragged to an edge of the screen it lands there once it is
let go of, and where it will land is shown until then. Super and an arrow step it from one to the next and over to the next
screen, `Placement::stepped` says how. One pulled off its place is itself again below the pointer. A window that cannot be as large
as the tile stays where it is. While Super is held a window is moved and resized by the mouse anywhere on it:
the nearest corner follows, a tile takes the line it shares along, and a maximized one is made smaller from where it lies.
One that is resized by hand is told its next size once it drew the last one, and then the newest only, so that a slow program is never behind
by more than one picture. After 250 ms without an answer it is told all the same, and letting go tells the last size at once.
A program that makes its window smaller while it fills its place is told the size of that place once more. Only one that insists, eight
times within a second, is let go to where it lay before.

**Tiles meet in two lines**, one upright and one level, kept as shares of what is free (`Split`) for each screen and desk. What lies on
both sides of a line is resized by it together, no further than the smallest any of them may be, and keeps its outer edge while its
next picture is on its way. A window put beside others takes what they leave; the first one on a desk begins with halves.

**Where the person chose so, windows are arranged and never cover one another** (`arranged = true` under `[windows]`, off as VDE comes).
Each desktop of each screen has a `Tree`, whose forks part an area in two by a line and a share and whose leaves are windows. One that opens
takes half of the window used last, along its longer side, and is told that size before it draws. Dialogs, windows of one size and those
seen on every desktop float, and lie above. One that is maximized, over the whole screen or put away keeps its leaf: put away, the others take
its room until it is back. One that is dragged off, closed or sent elsewhere loses it. `Desktop::keeps_the_trees` makes the trees
fit the windows each time these are told of themselves, so nothing else has to think of it, and leaves those of a screen that is gone as
they were until it is back. A line stops where a window beside it can be no smaller. A window that cannot be as small as its place is cut there on the right and below, its menus are not,
and while a line is dragged a picture that is late keeps to the side that does not move. One of
X11 is shown at whatever size it draws first, as such programs may never draw the size they are told.

A key turns that around for one desktop of one screen (`arranged_otherwise`), which is written down with the places of windows for the next
compositor and forgotten at the end of the session. A window that comes to an arranged desktop from one that is not takes a place there, and the
other way round it floats. The keys that step a window to half of the screen elsewhere go to the window beside here, of several to the one used last, and
from the last one on to the next screen; those that send it to the next screen have it change places with the one beside first.
One that is dragged off its place takes half of the window below the pointer, on the side that is nearest, or a whole side at the edge of
the screen. One that floated already stays loose but for that edge. A line is dragged where two windows meet, or from anywhere on
one of them while Super is held, and is in the middle again after two clicks. A floating window lies above the arranged ones of its own desktop only, so that one
over the whole screen stays covered by none of them while another screen is used.

How they are seen is `[side-by-side]`: a look, and what differs from what that look brings (`SideBySide::of`). The places in a tree leave no gap;
a window is its place without half a gap on each side, and what is free is made as much smaller, so that lines are found and dragged in the gap too.
`dressing.rs` adds the mark, the paleness and the line in hand only to what is shown on the screen: miniatures, the overview and a film of one
window have none of them. One that is pale hides nothing below it. One that is maximized or fills the screen and lies behind arranged ones is seen in its own place alone, so nothing
of it shows through gaps and pale windows. Where a program does not answer, its title bar says so, and an arranged window without one wears a strip that does.

**Where the person chose so, the keys follow the pointer** (`following.rs`): to the window it rested on for as long as
`typing-after` says, 120 ms unless chosen otherwise and at once with 0, which comes to
the front after a longer rest only where that is chosen too. Only the hand moving the pointer counts, never a window that opens,
closes or glides below it, and keys that something else moved meanwhile stay where they are.

**What the keys do is the person's choice**, but for what gets one out of trouble: Ctrl+Alt with a function key or Backspace and
Super+Escape, which come before all others. Louder, brighter and the like are chords as well, and work whatever else is held
unless that has a meaning of its own. Windows are switched for as long as what the chord holds is held, whichever chord that is. A chord is written by what is typed, `Bindings`, and looked up once as the place that has it
on the layout in use, so that a key that is pressed is compared with numbers only. A chord does one thing: given to another it is
taken from the first, after the settings have asked. A key that types is refused without another held with it. One that
only moves or takes away, such as Home or Delete, is given after the settings have asked, as no program hears it any more. What is held with a number is chosen for all ten at once, of which 0 is the last: they press a
button of the panel or go to a desktop, and any chord of its own comes first. So Super+0 is the usual size of the magnifier, unless numbers with Super
go to desktops, where it is the tenth and Super+Backspace takes its place (`Bindings::of`). A program that was given all keys by
`keyboard-shortcuts-inhibit`, such as a virtual machine, has them until Super+Escape. What a key starts is started by the panel, as
the compositor starts nothing. While the settings learn a key they are given all of them, those of the volume too.
Keys that a program asks for by the portal `GlobalShortcuts` are kept in the same file once they were granted, so that the
person changes them like all others. The compositor strikes them for `vde-portal`, which says who listens: one that nobody
hears goes to the window below, and each that is held is let go of when the session is locked. Under `[global-shortcuts.programs]` a program is given the keys it
wishes for without a question, as far as they are free, or is refused all, those it had too. What is not said is asked.

**Macros are played by the compositor on its own clock** (`shell/macros.rs`, `[[macros]]` in `settings.toml`), never by sleeping,
and wake nothing while none is playing or recording; when none is configured a key press pays a single branch check. Each macro
carries a name, whether it is on, a trigger (a key or chord, a mouse button, or a gamepad button), how it repeats (once, while
held, or until pressed again), an optional list of program names (matched like window rules against `app_id` or VDE's program
name), and steps of key down/up (using the same key names as chords, plus modifier and lock keys), button down/up, wheel
notches, waits in milliseconds, or any changeable VDE shortcut (`Does`). Bounds keep a macro or a hostile settings file from
flooding a program or the compositor: at most 128 macros (enough for dozens of programs while keeping trigger compilation and
lookup tiny), 256 steps per macro (bounds memory, file size and recording length), 30 s per single wait (long enough for real
cooldowns without looking stuck), 20 notches per wheel step, 64 program names per macro, 8 macros running at once, and a 50 ms
floor (at most 20 rounds a second) on each round of a repeating macro so a wait-free loop cannot spin the compositor or flood
an app. The trigger key or mouse button is taken from the window on both press and release; what the person holds and what a
macro holds are counted apart so one letting go never releases the other's. Played steps go straight to the focused window and
never trigger another macro or themselves. The modifiers of a chord that begins a macro are let go of for the window while it plays
and given back after, so that Ctrl+Alt+M types what was recorded and not its shortcuts, and a window given all keys by `keyboard-shortcuts-inhibit` (such as a virtual
machine) keeps them as before. Rescue chords come before everything, and `stop-macros` (Ctrl+Super+Escape by default,
changeable in `[keys]`, chosen to collide with no other shortcut or rescue chord), locking, sleep, switching sessions, focus
changes, settings reloads, sensitive prompts and device removal all stop running macros at once and release every key and
button they held. Gamepad triggers are watched by `vde-portal` (`macro_pads.rs` inside `Pads::watch`), chosen because it
already runs in every session as a part of the shell, watches `settings.toml` and gamepad hotplug without adding a daemon, and
can speak `vde_macro_pads_v1` through `vde_shell_v1` which only a part of the session may bind; it opens gamepads only while at
least one enabled macro wants a gamepad and only for devices carrying a wanted button, sending `pad_gone` on unplug. Because
VDE cannot take a gamepad button away from a game (as under [Gamepads](#gamepads)), the game still receives the button press
itself. Recording is offered only to VDE's own programs via `vde_macros_v1` (`vde_macro_recorder_v1`, client half `MacroRecorder`
in `vde-wayland`), and the compositor refuses anyone other than `vde-settings` while its window has focus; it streams keys,
buttons and wheel notches with compositor timestamps, each release only if its press was recorded too, until the stop chord, focus loss, 256 events or 60 s. Nothing is recorded
while locked, asleep, while a `vde_asking_v1` question or `hides_its_keys` prompt (polkit, keyring unlock, `vde-askpass`) is
shown, in `vde-keyring`, or in any `text-input-v3` field marked password, PIN, hidden text or sensitive data—only a single
`omitted` notice per sensitive stretch is sent, leaking neither characters nor length. As with the screen reader, the compositor
can only know what a program declares: a password prompt in a terminal or an X11 window that does not speak `text-input` cannot
be told apart from ordinary text.

**The Macros page in Settings** (`vde-settings/src/pages/macros*`, `Page::Macros`) sits beside Gamepad in the Devices group and
follows look C: a top list with per-macro switches, summaries, missing-field hints, a Safety card linking `stop-macros` to
Shortcuts, and a deeper editor with a proportional timeline bar and reorderable step list. Trigger capture listens for keyboard
chords, mouse buttons (refusing left click and warning on right click, VDE shortcut clashes via `Bindings::taken`, and duplicate
macro triggers), and live gamepad buttons through `vde_pads::LivePad`, with a keyboard-accessible picker leaf alongside it.
Recording runs `MacroRecorder` on a worker thread so the drawing thread never blocks; because compositor recording intercepts
keys, clicks and wheel over Settings while pointer motion still arrives, the page tracks the Stop button rectangle against
`Input::Pointed` and drops a recorded left click landed there while stopping the recorder, and when the `stop-macros` chord
ends recording it trims only the trailing modifier/key presses belonging to that chord without touching modifiers held earlier
for other steps. Macro names are drafted locally and committed only on Enter, leaving the editor or closing the window so half-typed
text is never written, and external `settings.toml` reloads are taken over while preserving stable macro IDs.

**What can be picked is data that is built in** (`vde-emoji`): every emoji of Unicode 18.0, all of which Noto Color Emoji draws, symbols
and special letters, with their names and search words in the four languages. `assets/unicode/items.txt` holds them in the usual
order, with the patterns by which tones are put on, and one file beside it for each language says one line for each of them; only that
of the language in use and the English one, for the search, are read. They are made anew by `cargo xtask emoji <folder>`, from a folder
that holds `emoji-test.txt` and `license.txt` of [unicode.org](https://www.unicode.org/Public/) (`license.txt` lies at its root, outside
`Public`) and `annotations/` and `annotationsDerived/` with `en.xml`, `de.xml`, `pl.xml` and `ar.xml` as CLDR has them in
[`common/`](https://github.com/unicode-org/cldr/tree/main/common). What CLDR does not name stands in `crates/vde-emoji/lang`.
What was used lately, how often, and which tones are worn is a file in `$XDG_STATE_HOME/vde/emoji` (`Lately`), read and written by
whoever draws the picker on a thread of its own. The row of those used lately begins with those used more than once, the most used
first, and ends with the latest; one passes another only once it was used oftener, and the row is made as the picker opens, so
nothing moves under the hand. Where an emoji shows two people, the tones are a grid, one person's down and the other's across.

**What is picked is written, or lent.** The picker is a second face of `vde-clipboard`, which is there already and is asked for both
(`Choosing`). It hangs from the text cursor, which the compositor tells it (`vde_launcher_v1.caret`). Where that is not known, as
in programs of X11, it lies over the middle of the window that is typed into (`vde_launcher_v1.window`), and without one at the
pointer. It says what was picked by `vde_shell_v1.insert`. Once its window is gone the program below is asked for a sign of life; if a field is open by then
(`text-input-v3`) the text is written into it. If none is, the compositor itself stands in for what was copied: it offers the text,
strikes the keys that paste, and shows the real copy again 300 ms after it was asked for last. That copy was never taken from its
program, so nothing is lost and nothing gets into the history. Only a copy that an X11 program holds is lost to it by that, as X11 knows
one owner at a time, and `vde-clipboard` gives its own copy of it instead.

**What begins with the session is what every desktop begins**: the entries in the `autostart` folders, but for those meant for other
desktops only. The panel starts them, once: the session names a file that says so and is gone with the display, and a panel that
comes back after a crash finds it. The settings turn an entry off by a copy of one's own that hides it, and never change one of
the system.

**Nothing in `vde-files`, `vde-settings` or `vde-launcher` looks at a disk while it draws or takes keys**, since one on a share may
never answer. Who needs an answer sends for it and goes on: what a typed path is, what is there already under the names that are
pasted, what Properties tells of, whether a program chosen for a file starts. What a folder is comes with its reading, such as
whether it lies far away or in a bin, so that drawing asks nothing. What is opened shows what it knows, the launcher the programs it
read last, and reads them anew meanwhile. What is changed is shown at once and written by one thread once it has rested
(`Resting` of the toolkit), which writes what still waits before the program ends. While changes of the settings wait, the file
is not believed, as some turn a thing over and would do so twice; it is read again once they are written. Tests hold this with a
FIFO, which nobody can open until the test says so.

**A double click or Enter in `vde-files` runs no program file** until that one file was allowed in its properties: a script opens
in a text editor instead, and for a program, a jar or the like Files says that it was not run, whatever program says that it opens
it. What was allowed is a list in the state of the desktop that names the place of each file with its device and inode
(`double_click.rs` of `vde-programs`), so that a file fetched over it is not run, and it is no attribute of the file, which an
archive could bring along.

**A search in `vde-files` goes below the folder** on a few threads of its own, at low priority (`finding.rs` of `vde-work`). It walks
level by level, the folders that programs fill last, follows no link and enters no other filesystem than the one it began on,
as `/proc/self/mountinfo` tells it, and stops at 5,000 results. Names are folded for case and accents (`sought.rs`), and files
up to 8 MiB that are text are read where the person asks for it,
and of a PDF document what its pages say, by a small reader of our own (`pdf.rs`) in the process that may open nothing; one that is
locked or only holds scanned pictures says nothing. What is found is an ordinary listing whose names are the way
from the folder, so that all that can be done with a file can be done with a result.

**What an unfolded folder holds is a listing of its own** (`unfolded.rs` of `vde-files`) beside that of the folder that is shown, which stays as it was read, so that a folder of 50,000 files costs nothing more. The
names of what is unfolded are the way from the folder too, and the order of the rows is that of the folder with the rows of each unfolded one put in after it. An unfolded folder is watched and read on its own.

**Photos lie by day before one of them was read** (`by_day.rs` of `vde-files`): the folder is shown by when its files were changed and with shapes of 3:2. Only then does a thread read when each photo was taken and how
large it is from the first bytes of the file, first of the 48 that are seen first, and the rest in one go. What was read is kept as long as the window is there. A folder is an album where seven of ten files are pictures.

**How far the files app is with its work is told from what the work says anyway** (`going.rs` and `pace.rs` of `vde-files`). Each step is kept with its moment, and a speed is taken no more
often than every 240 ms, so that the curve is drawn anew only then and nothing wakes once all is done. A place on the curve is a share of the whole and not a time: it grows to the right as
the work does.

**Many small files are copied eight at once** (`copiers.rs` of `vde-work`): threads of their own take them while one walks the
tree, large files one at a time, and a folder is given its rights and times once all that goes into it is there. A share of the
network and another computer over SSH take eight as well, since a small file there is mostly waiting for answers. Where a drive of
this computer at either end spins or says nothing of itself they go one after the other, so that no head is sent back and forth.

**A tab that is pulled off its window is dragged like anything else**, with a drag object of `xdg-toplevel-drag` beside it. Where
the button is let go over nothing the compositor says that a drop was performed before it cancels, so that Esc is told apart from
it; a window that is attached only then opens where the pointer was. A window that is carried is put back by Esc, and is seen
through while another window takes what it holds. A window that anything is dragged over for 0.7 s comes to the front. So does the one it is dropped into, with the keys;
the window that was carried lies above that one as long as it is there.

**The windows of a program with tabs are one process** (`house.rs` of `vde-toolkit`), each on a thread with a loop of its own. A
tab that goes to another window, or to one of its own, is handed over as a value in memory (`Parcel`). The drag carries only a
type of data named after the process and nothing to read, so no other program can take a tab or push one in, and a second
launch can only ask for what its command line says. It costs that a panic ends every window of the program. An editor started
from a terminal stays a process of its own, so that whoever started it can wait for it, as for `$EDITOR`, and so does `vde-files`
when it is asked to choose a file.

**A window that a press brought forward slips back when something is dragged from it** (`order_before_the_press`), so that a
picture can be taken from a folder that lies below the window it is meant for. The order and who has the keys are as they were before.

**Text is dragged as files are.** What is chosen in the editor is picked up by a press on it. Within the same text it is moved in one step
(`Action::Drop`), with Control and everywhere else it is copied. Whether something dragged is the window's own is known by the kind only this
process offers, never by what it says. A picture in `vde-view` that fits its window is picked up in the same way (`Canvas::gives`).

**A folder opens once something dragged is held over it** for 0.7 s, as do tabs (`opens_when_held` of the toolkit), and
`App::carrying_ends` says whether the drag ended in a drop. Where it did not, `vde-files` goes back to the folder, selection
and history it had before the first one opened, and the toolkit turns back to the tab.

A list goes on while something is held near its upper or lower edge (`hanging.rs` of `vde-toolkit`): after a short rest, by the time that
has passed and faster toward the edge, frame by frame. What lies below is asked anew each time, so whoever carries is told what would take it.

**Two folders beside each other are two views of one tab** (`beside.rs` of `vde-files`). The second has an id of its own like a tab, so
reading, searching and arranging know no difference; one of the two is in use, and the path, the foot, the keys and the name of the tab are
its. What is said in the other one turns to it first (`Message::In`). In the toolkit they are `Element::Halves`, side by side or one above the
other, whose line is moved and told as a share, and `Picks::has_the_keys` says which of several lists the keys go to. That line and the edge
of a side list are dragged, reached by Tab and told to screen readers as separators; the edges of a table's columns are dragged, and a column is also
made wider or narrower by Shift with Left or Right on its head, Shift and Enter giving it its usual width. Files are moved without dragging by cut, copy
and paste, and what was taken is said to a screen reader (`Desk::announce`), which shows nothing.

**What is written and not saved is not lost.** `vde-editor` keeps the text of every changed tab, with its file, language and
cursor, in `unsaved` below `$XDG_STATE_HOME/vde`, for the person alone. A thread of its own writes it a second after the last
key, and at least every ten seconds while somebody types without pause, each file whole and then renamed. Every editor process
has a folder of its own there, which its windows share, and holds a lock of the kernel on it, so only what a process left that
is gone can be taken over, and by one editor alone. A text over 32 MiB is not kept, nor anything by an editor that runs as root, and a file that cannot be read
is put aside in `unsaved/damaged`.

**A file that is neither UTF-8 nor UTF-16 is not guessed at silently.** `vde-editor` shows how its telling lines would read in
Latin-1, Windows-1252, Windows-1250, ISO 8859-2 or Windows-1256, with the likeliest chosen first, and writes it back in the one the
person said. A letter which that one lacks stops the save before anything is written. Such files are offered only where no byte is
empty and next to none is a control, so that programs are still refused.

**What is told about a file is read on another thread**, such as what a camera wrote into a picture (`vde-picture`) or how
long a film is (`media.rs` of `vde-files`). Files are not trusted: these readers take only as many parts and bytes as they
are set to, follow no place that lies outside the file, and leave out what they cannot make out. Which package put a program
where it is, and its version, is read from the databases of pacman, dpkg and RPM and the folders of Flatpak and Snap (`origin.rs`
of `vde-files`), so that no package manager is started. That of RPM is SQLite and far too large to load for one file, so
`vde-sqlite` reads only the pages that are asked for: the index of file names, and of each package that has one of that name its
header, in which the whole path is compared (`rpm.rs`). The older forms of it, ndb and Berkeley DB, are not read. A program of a
Snap is known by its entry or by the folder it lies in, before any package is asked, since `/snap/bin` only leads to `snap`
itself; its version is what the snap says of itself. A type 2 AppImage is never started or mounted to ask what it carries;
instead, `squashfs.rs` works out where its ELF ends from its own headers and reads the `.desktop` entry inside the SquashFS
behind it within fixed bounds on bytes read, links followed, and what each decompressor may yield, while a type 1 AppImage is
told as AppImage without a version.

**An archive is taken to be hostile** (`vde-packing`). Its names are cut into parts and any that would leave the folder refuse
the whole archive. Everything is written below a descriptor of a new folder, with `openat2` that follows no link and goes no
higher, and links are made after all files, each only where following it, through the other links, stays inside what was
unpacked. Devices are left out, and owners and setuid bits are not taken. What fills memory or a drive is bounded by what is really
read and written and never by what the archive claims. GNU and PAX sparse tar files are unpacked with their holes kept by seeking
between extents; locked ZIP entries squeezed by LZMA, xz or zstd are decrypted and verified in constant memory; and new archives
can be sealed with WinZip AES-256 (AE-2) or encrypted 7z headers, or changed by writing the new file beside the old. A change keeps the file's rights, the holes of a
tar, what it says for all its files, whose each thing in it is, its extended attributes and its devices and pipes, every entry of a ZIP
whose name is in it twice (`twice.rs`), and the lock of what it adds to, and is refused where it would leave the folder or give two things one name. A listing is refused
for the same names that unpacking refuses, and names each entry as unpacking asks for it. To unpack or pack is a work of `vde-work` like a copy: it is made under a
hidden name beside its goal, moved there once it is whole, and undone by the bin. What an administrator unpacks is given to whom the folder
belongs by descriptor, each folder after all it holds, so that nothing can be swapped for a link while root still writes.

**What is made can be split, thinned and proved.** An archive that is larger than wanted goes on in the next of its parts (`made.rs`, `.001` and on), which `cat` joins
and 7z opens, and which are read here as one file by opening the first (`whole.rs`). They are not changed. Hidden files and names with `*` and `?` are left out while the files are gathered
(`skipping.rs`), and counted the same way before. The originals go to the bin only after the archive was written through to the drive and read whole by another process, and one from which
something was left out, or that holds the archive, stays. `tar.zst` is written by an encoder of our own
(`zstd.rs`), as the one of `ruzstd` ends the program on some data and writes what cannot be read on other; `ruzstd` reads. Matches are found by chains of earlier places (`chains.rs`), and
what is left is written in Huffman codes and states (`huffman.rs`, `states.rs`) with a sum of the whole. A frame is worked out on a thread of its own, and frames follow one another, as the
format allows. The three levels are smaller than `zstd -1`, `-3` and `-9` on a tree of sources and on programs, and slower.

**To compress has one set of options for all** (`vde-compress`). It holds what is chosen, draws it as the dialog of Files (`view.rs`) or as the side of a new archive in Archives (`pane.rs`) out of
the same parts, and hands back an order for `vde-work`. Only the format and the level are remembered, in `compress.toml` of the state folder, never a password.

**`vde-archive` opens an archive as a folder is opened, unpacks it and makes new ones.** Each tab holds one archive with its own
listing, place, choice and work, and whatever a thread sends back carries a number that is given once in the running program, so
that it finds its tab, or is dropped where that one has gone on. The listing streams in from a worker thread and is kept whole
(`tree.rs`), while the rows (`Element::Many`) are those of one folder and of those unfolded in it, or of all below it while something is searched for. A file is
previewed without unpacking the rest, or opened from a private session folder. Archives that can be written are edited with
an undo through the bin, and entries are dragged out lazily over Wayland so nothing is unpacked until dropped. Beside the archive lies where it goes
(`app/destination.rs`): what is in that folder already and how much room is there, read once by a thread when the folder is chosen and when something has come
into it. While it is unpacked, `Watching::wrote` tells each file that is begun and its bytes once they are in place, gathered every 80 ms at most, and
`app/reach.rs` sums them up for every folder above, so that each row knows how far it is by a look into a map. A new archive is a tab of its own, listed from the
drive by the same tree. A folder that holds mostly photos is an album by day (`app/album.rs`), where a single entry can be read without the rest or the archive is small. The icons of kinds are drawn by `DrawnIcons` of `vde-programs`, which `vde-files` uses too. Such a drag says that its files are only made when
asked for, so that who takes the drop waits for them longer than for files that are there. What is opened from inside loses the right
to run, and what is started by its ending or is a binary program is not opened at all. Undo moves the changed archive to the bin
before the former one comes back. A listing of more than two thousand entries is searched and sorted on a thread of its own, and the
rows stay as they are until that is done. What is unpacked for a drag or to be opened lies in a folder that the running program
holds a lock on. It goes with the last window, which first stops what is still being unpacked, and after a program that was killed
the next start takes away every such folder that nobody holds.

**`vde-fetch` is the window over the engine `vde-fetching`, and the two meet in one file.** `engine.rs` turns what the engine tells into the
plain types of `fetches.rs`, which the window, its tests and its pictures are built on with a made-up engine (`made_up.rs`). Rows that did
not change keep their counted pointer on both sides, so a list of ten thousand costs a walk over pointers four times a second while
something runs, and nothing at rest. The details are asked for only for the one download whose page is open. Of a thousand links that were pasted two dozen are looked up at once and the others wait, and what
waits is dropped with the dialog. The keyring is asked on a thread of its own, as it may have to be unlocked first. One program serves all its windows (`behind.rs`): it tells the taskbar how far all of it is,
says once when a download is done or has failed unless somebody looks at the list, puts what ends within a second into one notification, and goes on without a window as an `Ongoing` of the
taskbar when it is closed with "Keep downloading". A second start hands its links to the first. A row is dragged with `shuffled` inside the list it can be selected in: the window moves it
at once and tells the engine where it ended up when it is let go. Sign-ins lie in the keyring by host, marked as those of this program. The cookies of
Firefox are read from its database and the log beside it (`vde-sqlite`) without opening either for writing, only for the host that
asked and only when they are chosen. It opens `magnet:` links, torrents and Metalink files, but any other program that does goes before it until somebody chooses,
which the settings let them do under the default apps. Who turns it on is offered what they copy as well: `vde-clipboard`, which hears of every copy anyway,
begins `vde-fetch --offer` for a link that ends like a file, and that process shows the notification and lives as long as it is there. `real.rs` tries the window with the real engine against a
server and a second engine on this computer.

- **The list is one table in groups** (`app/ordering.rs`): what loads, waits, has failed and is finished, each with its number, folded by its arrow. A head sorts within the
  groups, a second press turns it round and a third gives back the order of the queue, which alone can be changed by dragging. The totals over the columns are of
  what is not finished, folded or not.
- **A file is shown as it fills up** (`view/blocks.rs`), eight rows of blocks in the order of the file, seven for a torrent. The connections begin at even parts, so each of eight begins
  a row of its own. A block is full only once every byte of it is there, in four steps before, so that a tick changes a few blocks and the painter draws those alone. The engine tells which connection
  fills which part (`WorkedPart::by`), and a server that is pointed at lights what is still to come from it.
- **The speed of the last hour lies in the engine** (`lately.rs` of `vde-fetching`), one average for each second in which something ran, 3600 at most, and a minute of it for each download. The window
  asks for sixty points of a minute, five minutes or an hour, always of whole seconds, so the curve moves once a step and not with every tick. With nothing left that loads, the page of the
  speed wakes once a step until the curve has left it, and then rests.
- **One download can have a limit of its own**, set from its menu or its page with a few usual speeds, or a dialog with the control of the limits of all, for several rows at once. It is the
  engine's `Fetcher::limit`, kept in its list and told back in each row of the snapshot, so the window keeps no copy. Both limits hold, and the lower one rules.
- **A kind of file can have a folder of its own** (`kinds.rs`, by the ending of the name). The folder is chosen when a download is added, by the name the looking
  up told. One that is chosen by hand wins, a torrent of several files and what nobody has told a name of go to the usual folder. The engine's side makes the
  folder, and where that fails saves to the usual one and says so.
- **While something loads the computer does not sleep by itself** (`awake.rs`): `Inhibit` of `org.freedesktop.PowerManagement` on the session bus, which
  vde-portal serves and which keeps no screen lit. A thread of its own asks, so a slow bus never holds up the window. It lets go a moment after the last one
  that loads ends, so that a queue does not flicker, and the portal lets go by itself once the program has left the bus. Sharing, paused and failed downloads,
  and those waiting for their turn or an hour, do not count.

**Programs that speak aria2's JSON-RPC can hand their downloads to `vde-fetch`** (`rpc/`): browser extensions, scripts and front ends, by
HTTP POST and by WebSocket with aria2's notifications, both at `/jsonrpc`. It is off until it is turned on in the settings, on port 6800
unless another is chosen, and listens only while `vde-fetch` runs, with or without a window. It listens on 127.0.0.1 and ::1 and on nothing
else, and there is no setting for that. The HTTP and the WebSocket are read by two small modules of its own, as little of either is needed.
What is asked goes to the engine through `Served`, which `Fetches` requires, so the made-up engine answers the same calls. What is added
stands in the list like any other download, with no dialog before it, and is answered with the shapes of aria2's manual.

**Any web page can send a request to a port on this computer**, and that decides how it is guarded:

- **The secret.** 128 random bits, made when it is first turned on, kept apart from the preferences in `vde/downloads.secret` in the state
  folder, for its owner's eyes alone (0600), never logged, copied and made anew from the settings. Every `aria2.*` call needs it, each one
  inside a `system.multicall` too, and it is compared in constant time. A wrong one is answered after a pause, only so many wait at once,
  and the rest of that request is refused without being compared.
- **Who asks.** `Host` must name the loopback with our port, so that a name rebound to 127.0.0.1 gets nowhere. A request with an `Origin`
  is answered only if the origin is an extension of a browser. A web page and `null` are refused, WebSocket included, and so a front end
  that is served as a web page does not work while the same one as an extension does. There is no GET with JSONP.
- **How much.** The head, the body, a message in pieces, the depth and the length of a batch, the connections at once and the time of a
  slow sender all have limits. What cannot be read is answered with an error and ends nothing.
- **What a caller may choose** is not trusted further than its secret. `dir` is a folder the person has chosen in the settings, or lies in
  the home folder, reached neither by `..` nor by a link that leads out of it, with no hidden part. `out` is a plain name that is not hidden
  and that nothing has yet, and no file is ever written over. Only the links the window takes are taken, so no `file:` and no path. Cookies
  of a `Cookie` header go to the host of the link alone. Options that run a program or change where logs, cookies or certificates are read
  are not obeyed, as nothing is that is not named here. `changeGlobalOption` changes the limits of all and how many load at once.

A gid is made from the number the engine knows a download by and the time it was added, so it stays across a restart. What a program
removes is still told as `removed` until the program ends, and `purgeDownloadResult` takes what is finished or has failed off the person's
list, with the files left where they are.

**What is left out**, for the most part because the engine has no door for it: `user-agent` and every header but `Cookie` and `Referer`,
`split` and `max-connection-per-server` for one download, web seeds given with `addTorrent`, `changeUri`, `dir` and `out` in
`changeOption`, and the peer id, bitfield and choking of peers. `shutdown`, `forceShutdown` and `saveSession` are answered with an error.
A limit for all is rounded up to whole megabytes a second, as the settings have no finer one. The options of a download that are honoured
are `header`, `referer`, `dir`, `out`, `checksum`, `pause`, `select-file`, `http-user`, `http-passwd`, `max-download-limit` and
`max-upload-limit`, beside the `position` of the call.

**A picture is read the way it is meant** (`vde-picture`). It stands as the camera was held, and what a matrix profile,
`cICP`, `gAMA` or `cHRM` says of its colours is brought into sRGB, clipped where sRGB ends; a profile of another kind is left
aside. sRGB here is the signal of its reference display, a gamma of 2.2, so a picture that says nothing, sRGB or that gamma costs
nothing. An ICC profile that holds sRGB's curve in two pieces, in whatever corners, is read as that gamma as well: nearly every
camera and editor writes such a one to say sRGB or Display P3, their pictures were made by eye on the same displays, and a photo has to look like
itself without its profile. Any other curve is taken as it is. A moving GIF, APNG or WebP is decoded one picture after another (`Moving`), which
holds the file, the picture as it stands and what the last frame has to put back. A broken one is played as far as it goes.
The frames of a moving WebP are put together here and decoded as still pictures, as the decoder's own animation trusts sizes
that a file may lie about. Turning a file (`turn_the_file`) writes the orientation into the EXIF of a JPEG or WebP, so nothing
is lost; a PNG has its pixels turned and keeps depth, colour type and what else it holds, and an animated one has every frame
turned and moved to where it is then seen. A GIF keeps every block as it is, but for the size of its screen and the place and
pixels of each frame, which are turned and packed again, so that timing, loops, palettes and comments stay. A block of plain
text, which nobody draws, has its grid moved with the rest and its letters left as they are. The new file is written beside the old, synced and renamed over it.

**A still picture that reaches past sRGB keeps its colours for who asks**: `vde-view` (`Wanted::with_colours`), and the
wallpaper with the lock and the login screen, which hang it by the same code (`Scenery::in_its_own_colours`). The small
pictures of the wallpaper in the settings ask for none. The wallpaper is made to fit the screen with its eight bits as they are
in the file, and the colour taken from it for the accent is brought into sRGB first (`shown_in_srgb`). Its corners have to reach past sRGB and at least one of its pixels too, which the reading process looks for; then its eight bits
are handed over as they are in the file, with corners and curve beside them (`Colours` of `vde-color`, carried by
`vde_core::Picture`). What the reading process says of them is checked again by who asked (`are_plausible`) and dropped if no
picture could have them. Who does not ask, and every other picture, gets sRGB as above. So do, even where asked, moving
pictures that are not deep (below) and GIF, films and a profile that `Profile::described` does not take (not of a screen or a colour space, no
white, or curves it cannot hold). A JPEG without a profile may say Adobe RGB by its EXIF alone (`ColorSpace` 2, or the `R03` of
DCF), as cameras write it, and is then read as Adobe RGB, as is what a raw file carries where only the raw file says so.

**A picture of more than eight bits keeps them, and its light past white, for `vde-view`**, the one that looks at a
picture with its colours (`Wanted::with_colours`). That is a PNG of sixteen bits that holds more than eight would, and one of any depth whose `cICP` says PQ or HLG.
An opaque one is carried as ten bits a channel in the codes of its own curve, packed into the four bytes a pixel of eight bits takes
(`Deep` of `vde-core`, `deep.rs` in `vde-picture`), so memory, limits, cuts and turns are those of every picture, and one of eight
bits goes the way it always went. Half floats would double all of that, and ten bits are enough in a curve made for the eye: a linear
or nearly linear one is written anew in gamma 2.2. Halvings are averaged in light by the picture's own curve. The reading process measures
how bright it gets, with white at 1, and the program checks that as it checks corners and curve. Where `Profile::described` does not take a profile, because it is grey or ten bits
cannot say its curve, the samples are written anew in gamma 2.2 through the curve of the profile itself.
Everyone else, the strip, the wallpaper, the lock and the login screen among them, gets eight bits, in which PQ and HLG
are rolled off to white by BT.2390 rather than clipped. The frames of an APNG are too, from 1000 nits, as its light is not measured for them.

**What is deep and see-through, and every frame of a deep APNG, is carried in half floats** (`Lit` of `vde-core`, `lit.rs` in
`vde-picture`): light itself in the picture's own corners, white at 1 and more past it, multiplied by the alpha. Ten bits a channel leave
two for clearness, and ten-bit codes cannot be laid over each other. Light can, so halvings, frames and the window under it are all mixed by plain sums,
and nothing is clipped before the window rolls it off. A pixel takes eight bytes, so limits count bytes: a still one may have half as many pixels as
another (64 Mi), a moving one half of that, as several of its frames are held at once. What is larger is shown in eight bits
as for everyone else. What the reading process writes is looked through once its room is sealed: no number that is none, endless or less
than 0, and no alpha past 1.

An APNG is deep if its `cICP` says PQ or HLG, or if one of its frames of sixteen bits (in the first 256 MiB of samples) holds more than eight would, which is found
out as it is opened. The PNG specification wants samples laid over one another in light and not as they are encoded (13.16), so a deep one is, while one of eight
bits is blended in its codes as it always was. **Its light is one number for the whole play**, settled before the first frame is shown and the same
for the still first look: the brightest pixel the file tells of (`cLLI`), else the brightest of the screen it was made on (`mDCV`), else the
brightest of all its frames, which are gone through once as it is opened. Of a longer one than 256 MiB of samples only so much
is gone through, and it is taken to reach 1000 nits at least. The number is never raised later. The roll-off hangs on it, so a brighter frame that
raised it would make all that stands still jump; what is brighter than was told is clipped there instead. Going through costs as much
as decoding, 0.1 s for each 4K frame of sixteen bits, so about half a second at most.

**A JPEG with a gain map is as bright as the screen can** (`gain.rs` of `vde-picture`, for who asks with the screen's light past
white). The map is found by the Multi-Picture index and read by ISO 21496-1, else Android's `hdrgm` XMP, else Apple's. By the first
two, each channel is `(base + base offset) · 2^(W · mix(least, most, map^(1/gamma))) − bright offset`, where `W` is how far the
screen's stops reach from the least to the most the map is made for. Apple's is `base · (1 + (H − 1) · map^2.2)`, where `H` is the
headroom of the picture, from its XMP or the camera's notes, or that of the screen where that is less. The result is a deep picture
in PQ. On a screen with no light past white the map is not decoded, and the base picture is shown as it always was. `vde-view` hears
of the light by `App::is_lit` and reads such a picture again when it changes.

**A picture is there before it is whole** (`vde-view`). Two threads have what is shown decoded, and then the two before and after it, so
that a step shows what is ready. A large one is first shown from a halving of at most 4096 pixels, and what is closer comes in
pieces of 512, each with its own halvings, of which the smallest that is large enough is drawn. Its small picture in the strip is
made from those as well, and only what lies further off is read for the strip alone. Turned, it is seen turned at once from what
is held, while one thread turns the files in the order that was asked; what was read before is dropped, since every turn and
every change of a file is counted, and a reader compares the count it began with. A moving picture has a thread that decodes one
frame ahead and leaves frames out rather than fall behind.
The folder it lies in is one more step of the zoom (`viewer/album.rs`): an album by day, as in `vde-files`. When each photo was taken and how large it is (`days.rs`) is read once its folder is listed, for at most 150 ms before the
strip is shown; what is left is read after that and the order is made anew. Previews of 300 pixels for the album are asked for by what is in sight, 240 are kept at most and 60 once a picture is open. A photo that was not read ahead
is shown from its preview, in its true size, until it is decoded, so a picture is there from the first moment it grows. All of it is decoded in the confined process as before.
How a picture flies is known to the toolkit alone (`page/flight.rs`, `face/flying.rs`): each page tells where its tiles and its canvas lie, and when one key goes from a tile to a canvas or back, the next pages are drawn in between.
It steps through a folder in the order `vde-files` shows it: both read the order of each folder and the general one by
`Orders` of `vde-work`, and the list is made on a thread of its own, anew when the folder or either order changes.
Cropped (`cut_out` in `vde-picture`), a picture is written anew, upright and in sRGB. Of what the camera wrote only what is known to
be harmless is copied, field by field, since previews and the notes of the maker would still show what was cut away. The new
file is whole before the old one goes to the bin, and has its owner, rights and attributes. It is put in place by a rename that goes
over nothing: where that fails the old picture comes back from the bin, beside whatever came there meanwhile.

**A JPEG is cropped without being encoded anew**: its coefficients are read, the blocks under the frame are kept and written
with Huffman tables of their own, as one sequential scan, so every sample is the very one it was, and its colour profile and
orientation stay. That only works from a block line on the two sides where the file begins, which the orientation may put right
or below, so the frame keeps to those lines where the person sees it (`Grid`), until "Crop without loss" is taken off. On the
other two sides a block that reaches past the new edge is the one exception (`remade.rs`): it is decoded, filled past the edge
from the samples that stay and quantized again with the file's own tables, so that nothing that was cut away is left in the file,
and a sample that stays may move by a few levels there. Only a sample of colour that stands for kept and cut pixels alike still
holds both. Blocks wholly past the edge are blank. What the EXIF alone said of Adobe RGB is written into the new file again, as
the samples are still in it. Arithmetic, 12-bit and lossless JPEGs, and any that is broken, are encoded anew.
A PNG of 16 bits, or of any depth in PQ or HLG, keeps its samples and what says what its colours mean, and nothing that could
tell of the rest.

**A JPEG with a gain map is cropped with its map** (`gain/cut.rs` and `gain/told.rs`), so the new file is as bright as the old one. Where the
base was cut without loss and the frame falls on whole samples and the blocks of the map, the map is cut without loss as well. Everywhere else
it is read from its samples and encoded anew at quality 98, grey or in three channels as it was. The frame is then a fraction of a sample, so
the new map has as many samples as the frame covers, rounded up, and each takes the light of the very place it lies on, mixed from the two
nearest each way, to 1/256 of a sample. Only samples the frame touches are mixed. One that stands for kept and cut pixels alike still holds
both, and at the very edge the light may be off by half a step between two samples. The map is turned upright together with a base that is
encoded anew, and lies as it was stored beside one that keeps its orientation.

What says how the map is read is written anew from the numbers that were read, never copied as a whole: in ISO 21496-1, whose fractions
come out as the same numbers, and in `hdrgm` with the directory of Google's container. The Multi-Picture index points to the map. Apple's
curve can be said by neither, and its headroom lies in the notes of the camera, which do not go along. Its samples are therefore changed so that
the same light comes out of a straight line in stops: the same on a screen that reaches the headroom of the picture. On one that reaches
less, the middle of a picture of eight times white is up to an eighth brighter, as ISO 21496-1 goes there in stops and Apple in light. A base encoded anew is in sRGB, so a
map with numbers or samples of its own for each channel says by a profile which colours it was made for. `hdrgm` cannot say that, and is
written beside it only if the original had it. A map that is broken, or larger than its base, is left out and never fails the crop.

**Which program opens a kind of file is kept in the person's own `mimeapps.list`**, read and edited by `Openers` in `vde-programs`
for both the file manager and the settings, leaving everything else in the file untouched. Lists of the desktop and of the system are read
in their order of precedence beside the person's own list, and only the person's own list is written or has an entry taken back (leaving an
empty `[Default Applications]` section out). `Mimes` resolves aliases to their canonical type, keeps endings per type in order of glob weight,
and reads `<comment xml:lang="…">` in the person's language with English as fallback. In Settings, the Default apps page marks a kind whose
types do not all open in the same app, and leads from Files to "By type of file", which catalogs every known file type (leaving out
`x-scheme-handler/*` and `inode/*`) once on its loading thread, groups the person's own choices first while keeping rows in place until
reopened, trims groups above 100 rows behind "Show all", and reloads when `mimeapps.list` changes.

**The chosen terminal is kept in `vde-xdg-terminals.list`**, the list `xdg-terminal-exec` reads for this desktop alone, so that the choice of another
desktop stays as it is. `terminal` in `vde-programs` takes the first in that list that is installed, then the first in the person's `xdg-terminals.list`.
If nobody chose, it is `vde-terminal` from beside the program that asks, then vibeterm, and only then `xdg-terminal-exec` and the terminals it knows. The entry of a terminal says with `X-TerminalArgExec`
what comes before a command, and a folder is given to it as the folder it is started in.

**What the machine is made of is read from `/proc`, `/sys` and `/etc` on another thread**, never by starting programs, with the
graphics card's name taken from the Vulkan adapter `vde-render` already opened; copying those details leaves out the machine's name
and anything private.

**What belongs to the whole machine is asked of the services of the system**, such as the clock and its time zone of
`timedate1`. `vde-status` speaks to each on a thread of its own, hears what it says of changes (`served.rs`) and never
starts it for nothing: polkit asks the person where the service wants it, and a page whose service does not answer offers
nothing that cannot work. Another time zone, whoever set it, is
seen by the link it is said in (`ZoneWatch` in `vde-dates`), so clocks and the night light turn to it at once.

**The network is NetworkManager's**, and `vde-status` only asks it. A saved profile is read whole, only the keys the person
changed are changed, and it is written back with `Update2`: what VDE does not know stays, and as no secret is sent along,
NetworkManager keeps those it has. A network with an account is joined with its server checked, by the certificates of the
system together with the domain the server must have, or by a certificate file, unless the person switched that off with its
warning beside it. One of WPA3 with keys of 192 bits is joined by a certificate alone, which only the settings can choose, so the panel leads
there. Nothing says beforehand that a hidden one is of that kind, so the person says it in its form. A saved network that turns this computer away is asked for its new password where it stands, that of Wi-Fi or of the account it names, and
only that is changed in what is kept. A wired connection with an account has no point in the air to be listed by, so it has a row of its own
while a cable is in a port that nothing is joined on, and pressing it goes the same way. In the panel the row is on the page of the network, not on
that of Wi-Fi, and a tile leads there while one waits. A WireGuard file is read as a file of a stranger: bounded in size and in what it may list, and its `PostUp`
and like lines are never run. One in a QR code is read from a picture, which is opened by the process that opens all pictures of strangers, and goes the same way. One
held before the camera is read in the page itself (`pages/networks/scan.rs` on `vde-eye`): offered only while the camera portal says there is a camera, tried at most ten times a second on a thread apart
and only on the newest picture, which costs 18 to 32% of a core while no code is found (`rqrr`, 1080p at half the size and 720p whole). The camera is let go of as a tunnel is read, and with Cancel, another page, a search, a
hidden or closed window and the lock. Shown as a
code for a phone it holds the private key, which is asked of NetworkManager for that alone. A new key and its public one are made by X25519 on `crypto-bigint` (`x25519.rs`). A saved tunnel is opened without its private key, which is
asked of NetworkManager only when the person asks to see it. A save asks for the kept keys and sends them all back, as NetworkManager keeps the old ones
only where it is sent none at all (`kept_tunnel.rs`). Of a saved OpenVPN tunnel the settings change its name, servers, port, protocol, user name and
password (`kept_openvpn.rs`). All else the plugin keeps of it, its certificates among it, goes back as it was read. A server written with a port or
protocol of its own, as `host:443:tcp`, is shown and kept as it is written.

**Whether a tunnel of WireGuard works is told by what came from its server** (`pulse.rs` of `vde-status`), as the kernel tells the last handshake to root alone and NetworkManager not at
all. What the interface received is read from `/sys`, which takes no rights. While somebody looks, at the page of Settings or the quick settings, a packet for an address
nobody has goes into the tunnel every 5 seconds, and a server that lives answers what it was sent within 10 even where it has nothing to say. Nothing for 15 seconds and it
is told as silent. Since when a tunnel is on is the age of its address, which the kernel tells everybody. `Standing` in `vde-connections` makes one sentence of it, for the
page, the panel and its tile. The address the world sees is not told: no one can say it but a stranger on the network, and VDE has none it would ask.

**Nothing goes past a tunnel that blocks, because the kernel has no way for it** (`blocking.rs`). There is no firewall of VDE: a second profile beside the tunnel, a device of
the kind `dummy` named `vde-guard`, holds rules of routing for IPv4 and IPv6, and NetworkManager puts them there as it puts any. They are, in this order: what WireGuard itself
sealed, known by its mark, goes out as ever; what belongs inside and every question for a name go into the tunnel's own table or nowhere; the house, where it is let through,
goes by the usual table without its way to the world; all else goes into the tunnel's table or is unreachable. A tunnel that drops only empties that table. The profile is kept by NetworkManager and is its own to turn on, so a tunnel that
turns on by itself is blocked for as the computer starts, before any network is there and before anybody logged in. As it also brings a server of names that nobody has,
behind the tunnel's own, a resolver is never left with that of the network alone.
Being there is what says that a tunnel blocks. Where its tunnel is gone, the page offers to take it away, and turning the tunnel off always turns it off too.

- A name cannot be asked while names go only through the tunnel, so that of the server is looked up as the block is switched on and its address is kept in the tunnel
  (`pins.rs`), and looked up anew by "Connect again". What was changed in a tunnel for it is marked there and undone with it, and nothing else is.
- **A program that ties itself to one network card goes past it where that card has a way**, which takes no rights on Linux since 5.7. This holds back what a program does without
  thinking of it, and is no wall against one that means to get out.
- Other tunnels may be on beside it, and only what they list goes into them. Names are then asked of the tunnel for everything alone.

**Programs can be left out of a WireGuard tunnel, or only chosen ones routed through it** (`vde-bpf`, `vde-work`'s `tunnel_apps.rs`, `vde-helper tunnel-apps`, `vde-begin`, `vde-status`'s `blocking.rs`, `pins.rs`, `kept_tunnel.rs` and `keeper.rs`). Each tunnel keeps one of three choices in `vde-config` (`[vpn.tunnels."<uuid>"]`), defaulting to every program: `all`, `except` ("All except selected") or `only` ("Only selected"), with desktop identifiers chosen from installed apps. Configs from before load unchanged.

- **eBPF instead of nftables, and the oldest kernel.** `vde-bpf` shares the pure-Rust BPF ELF assembler with `vde-traffic` and loads nine small programs via `aya` without C, `nft` or a shell: `cgroup/sock_create` (Linux 4.10) sets `sk->mark` on every new IPv4/IPv6 socket at creation time; `cgroup/connect4`, `cgroup/connect6`, `cgroup/sendmsg4` and `cgroup/sendmsg6` (Linux 4.17) redirect port 53 DNS to the network's DNS (`except`) or the tunnel's DNS (`only`), recording the original address by socket cookie (`bpf_get_socket_cookie`, Linux 4.19) in an LRU hash map; `cgroup/recvmsg4` and `cgroup/recvmsg6` (Linux 4.19) and `cgroup/getpeername4` and `cgroup/getpeername6` (Linux 5.8) restore the original peer address on replies when the peer matches the active target DNS server. Dual-stack IPv4-mapped IPv6 addresses (`::ffff:a.b.c.d`) in `connect6`/`sendmsg6`/`recvmsg6`/`getpeername6` follow the IPv4 rules and share the `peers4` map with `connect4` (because Linux's `tcp_v6_connect` delegates mapped TCP connections to `tcp_v4_connect` before `getpeername6` runs). Links and the config map are pinned under `/sys/fs/bpf/vde/tunnel-apps/uid-<uid>/g-<n>/` via `bpf_link` (Linux 5.7), so they stay active after `vde-helper` exits; live updates to the same slice inode write the pinned `config` map in place without detaching, while slice changes or replacements attach and pin the new generation before unlinking the old one so no socket is ever created unmarked. Together with `getpeername4/6`, the oldest supported kernel is **Linux 5.8** (verified live on Linux 5.14 and Linux 7.3).
- **Dedicated user slices leave zero gap and ask for a password at most once.** Chosen apps are started by `vde-begin` inside a transient scope beneath `app-vde_direct.slice` (`except`) or `app-vde_tunnel.slice` (`only`). Because cgroup BPF programs inherit to every child scope, `vde-helper` attaches once to the slice and never runs when an app starts. First enablement asks an administrator once (`vde.helper.tunnel-apps-access`, writing the UID to `/etc/vde/tunnel-apps`); subsequent apply and clear errands (`vde.helper.tunnel-apps`, `allow_any=no`, `allow_inactive=no`, `allow_active=yes`) need no password. Clearing one's own rule needs no `/etc/vde/tunnel-apps` entry, and revoking permission (`tunnel-apps-access` with `false`) also unpins and removes any active state immediately. Every input is validated as untrusted: protocol version, UUID, reserved mark range, bounded DNS server lists, and cgroup paths opened relative to `/sys/fs/cgroup/user.slice/user-<PKEXEC_UID>.slice` via `openat2` (`RESOLVE_NO_SYMLINKS | RESOLVE_BENEATH`), verified to be `cgroup2` (`0x63677270`) and re-checked by `(st_dev, st_ino, st_nlink > 0)` after attach so a vanished cgroup is refused and unpinned.
- **Routing-rule table (IPv4 and IPv6 alike).** WireGuard's sealed outer mark is `<wg>` (default `0x5644`); per-app marks are `0x5645` (`bypass`, bumped to `0x5647` if `<wg>` collides) and `0x5646` (`chosen`, bumped to `0x5648` on collision):

| Priority | `all`, block off | `all`, block on (`vde-guard`) | `except`, block off (tunnel) | `except`, block on (`vde-guard`) | `only`, block off (tunnel) | `only`, block on (`vde-guard`) |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `lookup local` | `lookup local` | `lookup local` | `lookup local` | `lookup local` | `lookup local` |
| 4390 | — | — | `fwmark <bypass> lookup main` | `fwmark <bypass> lookup main` | — | — |
| 4400 | — | `fwmark <wg> lookup main` | — | `fwmark <wg> lookup main` | — | `fwmark <wg> lookup main` |
| 4401 | — | `to <inside> lookup <wg>` | — | `to <inside> lookup <wg>` | `fwmark <chosen> to <inside> lookup <wg>` | `fwmark <chosen> to <inside> lookup <wg>` |
| 4402 | — | `dport 53/853 lookup <wg>` | — | `dport 53/853 lookup <wg>` | `fwmark <chosen> dport 53/853 lookup <wg>` | `fwmark <chosen> dport 53/853 lookup <wg>` |
| 4403 | — | `to <inside>` / `53,853` `unreachable` | — | `to <inside>` / `53,853` `lookup 22083` (v4 sink on `vde-guard`) / `unreachable` (v6) | — | `fwmark <chosen> to <inside>` / `53,853` `unreachable` |
| 4404 | — | `to <other/house> main suppress 0` | — | `to <other/house> main suppress 0` | `fwmark <chosen> to <other> main suppress 0` | `fwmark <chosen> to <other/house> main suppress 0` |
| 4405 | — | `lookup <wg>` | — | `lookup <wg>` | `fwmark <chosen> lookup <wg>` | `fwmark <chosen> lookup <wg>` |
| 4406 | — | `unreachable` | — | `lookup 22083` (v4 sink on `vde-guard`) / `unreachable` (v6) | `fwmark <chosen> unreachable` | `fwmark <chosen> unreachable` |
| 32764–32765 | NM `not fwmark <wg> lookup <wg>` / `main suppress 0` | NM (below `4406`) | NM `not fwmark <wg> lookup <wg>` / `main suppress 0` | NM (below `4406`) | disabled (`ip4/6-auto-default-route=0`, `route-table=<wg>`) | disabled (`ip4/6-auto-default-route=0`, `route-table=<wg>`) |
| 32766 | `lookup main` | `lookup main` | `lookup main` | `lookup main` | `lookup main` (all other apps) | `lookup main` (all other apps) |

In `except` mode with the block on, IPv4 rules `4403` and `4406` route blocked packets into table `22083` (`0x5643`, a `0.0.0.0/0` route on the `vde-guard` dummy interface) instead of `unreachable`: blocked packets are dropped inside the kernel's dummy driver without ever leaving a physical interface, while incoming IPv4 replies (including DNS replies) for bypassed apps still pass Linux's loose reverse-path filter (`rp_filter = 2`, the Fedora default) even when the tunnel is down. Strict `rp_filter = 1` rejects asymmetric replies for policy-routed WireGuard bypass just as it does for WireGuard itself.

- **Fail-closed for `only`, fail-safe for `except`.** `vde-helper` writes a root-owned state file `/run/vde/tunnel-apps/<uid>/state` containing the tunnel UUID, mode, active pin generation and exact slice cgroup inode. Before releasing a held child in `vde-begin`, if the app belongs to an `only` rule, `vde-begin` verifies the state file is root-owned and matches the live slice cgroup inode and confirms `/proc/<pid>/cgroup` is inside `app-vde_tunnel.slice`; if the helper was refused or died, the rule does not yet stand while the tunnel or its guard is active, or scope placement fails, `vde-begin` kills the held child before `exec` and notifies the person. When a blocking `only` tunnel drops, `vde-guard` keeps `4406` (`unreachable`) for `<chosen>` while other apps keep using `main`. Loopback DNS refusal is decided per family: when an `only` tunnel has no IPv4 DNS, direct queries to all of `127.0.0.0/8:53` (including `127.0.0.1`, `127.0.0.53`, `127.0.0.54`, and their `::ffff:127.x.y.z` mapped forms) are denied with `EPERM`; when it has no IPv6 DNS, `[::1]:53` is denied with `EPERM`. For `except`, any failure leaves sockets unmarked so traffic goes the safe way: into the tunnel. Settings shows every fault plainly beside the list.
- **Cleanup.** When the tunnel closes, stands aside, is switched back to `all`, permission is revoked, or the session ends, `vde-helper` unlinks every pinned link and map under `/sys/fs/bpf/vde/tunnel-apps/uid-<uid>/` and removes the state file, and `pins::released` restores the NetworkManager profile (`dns`, `dns-search`, `fwmark`, `ip4/6-auto-default-route`, `route-table`, `routing-rules`) to its prior state.
- **What does not hold.** Already running apps keep their open connections; changes take effect when an app starts anew. Direct port 53 queries (including `127.0.0.0/8` local resolvers and `::1`), IPv4-mapped IPv6 DNS, and DNS-over-HTTPS / DNS-over-TLS are steered per-app. However, on systems whose `/etc/nsswitch.conf` lists `resolve` before `dns` on the `hosts:` line (such as Fedora), ordinary glibc name lookups go over varlink (`/run/systemd/resolve/io.systemd.Resolve`) to `systemd-resolved` in `system.slice`, outside the app's cgroup, and therefore follow the system's global DNS (outside the VPN in `only` mode, or through the VPN in `except` mode); Settings reads `/etc/nsswitch.conf` and warns plainly when `resolve` precedes `dns`. Apps whose network work runs in another scope or process — Flatpak (`app-flatpak-*.scope`), D-Bus activated services, or a single-instance browser handing a launch to an already running window — may not enter the slice. Like the block itself, this holds back ordinary traffic and is no wall against a program that means to get out.
- **Testing.** Routing rules across all three modes, both families, and drops are tested in isolated namespaces (`cargo nextest run -p vde-status --run-ignored all -E 'test(/^leaks::per_app_routing_rules_work_across_all_modes_families_and_drops$/)'`), and live cgroup2 eBPF attachment, DNS redirection (including mapped IPv6 and per-family loopback), 100-update zero-gap socket checks, revoke cleanup, and teardown run in a virtual machine via `cargo xtask tunnel-apps-test` beside `cargo xtask traffic-test`.

**`vde-consent` turns tunnels on and off as the networks change** (`keeper.rs`), since it is there for as long as the session. A network is trusted by its profile, and of those in the air only one with a password can be,
as anybody can call an open one by the same name. Trust in a cable is trust in every cable that goes by the same profile. A place is trusted once every network in use there is. Where it is, a tunnel that turns on by itself steps aside, and its block with it, by a profile
of NetworkManager that is never written down and ends with the program that asked for it. What the person switched by hand stays so until the next network. A page that wants a sign-in first is reached the same way: for
five minutes, asked for in Settings, and no longer than Settings is open.

Its leaks are looked for with a NetworkManager and a WireGuard peer of their own in namespaces of the kernel, which touch nothing of the machine:
`cargo nextest run -p vde-status --run-ignored all -E 'test(/^leaks::(nothing|a_tunnel_follows)/)'`.

**What a VPN asks for as it is turned on is asked by `vde-consent`**, which is NetworkManager's secret agent (`secret_agent.rs` of `vde-status`). It hears
NetworkManager alone, by who owns its name, asks only where it may and only for what is missing, and a code with the words the server sent. What is
kept of an answer is for NetworkManager to say by the tunnel's own flags. Where they leave a password to the person's own agent, it lies in the keyring, by the
names GNOME gives it, and is taken from there until the server refuses it. A code never is, nor what is to be asked each time. A keyring that is locked is only
asked to open where the person may be asked. While a tunnel waits for the person it is not given up on, and its switch calls it off.

**A VPN of OpenConnect is signed in to in the person's own browser** (`web_sign_in.rs`). The agent runs `openconnect --authenticate` without rights, which
listens for what the browser brings back, and hands its session to NetworkManager. The program it is given as a browser is `vde-consent` itself, which opens a page of
`https` in the usual browser and nothing else, as the address comes from the server. A certificate that does not fit ends it, and nothing a server asks in a form of its own is answered.

**A network is joined, and a tunnel open, only once NetworkManager says that it is activated.** What is on its way there is told apart (`is_joining`, `is_opening`),
whoever began it, so the panel and the settings show the same work.

**An OpenVPN file is read by VDE itself** (`openvpn.rs`), as NetworkManager's plugin imports one only as a library inside the program that asks. It goes
into the keys that plugin keeps, only where the plugin is installed. What would run a program is left out and named, and so is all that is not taken
over. The certificates, those inside the file and those it names, are written to `~/.cert/nm-openvpn` for their owner alone, where SELinux lets OpenVPN
read them, and go with the tunnel. A password file it names is never read, so that no file of a stranger sends another one to a server.

**A password that is set leaves the settings only as a hash** of `yescrypt`, made on a thread of its own and handed to
AccountsService, never on a command line and never to a log. The picture of a person is the one AccountsService keeps,
which the login screen, the start menu and the settings all read.

**Which programs have sent notifications is remembered in `$XDG_STATE_HOME/vde/notifiers`** so the settings can offer a switch for
each; a silenced program's notices wait in the notification centre without appearing on the screen, except urgent ones. The list holds 200 names,
is read once and then held in memory. Once it is full, the one that was not heard of for longest makes way for a new one.

**Only parts of VDE show a level**, the card of the volume that passes Do not disturb. The same hints from any other program make a common notice. Who waits for a
button of its notice believes only the connection that answered when it was shown, as any program can send such a signal to another.

**A program in a sandbox replaces and takes back only its own notifications**, however it reaches the service (`sandbox_of` in `vde-kin`). A Flatpak is known
by its name, as the proxy that carries its words says which it is, and a sandbox of another maker by its mounts, which are not ours. An `xdg-dbus-proxy`
outside of one, and what cannot be looked at, answers for itself alone. A number of another is given a new one. Programs outside a sandbox go on as the standard has it, as `notify-send -r` comes under a new name each time.

**A notification is a card that the toolkit draws**, from the same `News`, `Level` and `Caption` on the screen and in the
notification centre. The surface of the cards takes the pointer only where one lies. A card's time rests while the pointer
is on it or its stack, and nothing is drawn again while it runs. Pictures are scaled down as they come in, and only the few
newest keep a wide one. An answer is asked for by the action `inline-reply` and sent back
by `NotificationReplied`, as KDE does it. From the notification centre too, which offers the field only while the program that
asked is still on the bus.

**A card waits to be seen.** Its time stands still while it waits for room behind those that are shown, while nobody has
touched anything for half a minute and no window keeps the screens lit (`ext-idle-notify-v1`), and while the session is locked, by
whichever program, as the compositor tells it over `vde_windows_v1`. With `[ease.hearing] notices-stay` on, no card ends by its
time at all until the person dismisses or opens it, though what its program withdraws is still closed and the most shown at once
stays as set. While the notification centre is open, what comes goes into it and not
over it: the panel says when it looks (`Gather`) and when it looks away (`LookAway`), and one that leaves the bus looks no
more. A card dragged toward the panel is carried as a drag of a kind of its own with nothing to read. The bell only says
that it takes it, and `vde-notifications`, which began the drag, puts the card into the centre, so no program learns
anything and none can put a card of its choosing away.

**A click on a notification brings its window up by a token.** The compositor gives `vde-notifications` one as it is a part
of the shell, and it is told with `ActivationToken` before `ActionInvoked`, both to the sender alone. Only the parts of VDE
may choose from the notification centre, as whoever could would get such a token at will. Where a notice has no `default`
action and names a program by `desktop-entry`, its window is brought up instead.

**A notice sounds where its program asks for it**, by `sound-name` or `sound-file`, and while not to be disturbed only if it
is urgent. A name is looked up in the chosen sound theme and in `freedesktop`. A thread of its own finds, reads and decodes
the sound and hands it to the sound server as an event; what comes while one plays, or just after, is let go. With visual alerts
on (`[ease.hearing] flash`), a notice that sounds — or would if sounds were on and is not silenced — asks the compositor to flash
over `vde_shell_v1::flash` (which only parts of the shell may send), never while locked or kept quiet; `xdg_system_bell_v1`
triggers the same flash. The compositor caps flashes to at most one a second over everything (dropping what arrives meanwhile),
fades a soft wash of the theme's text colour up to 40 % over 400 ms (or holds a still border of 6 logical pixels at 50 % when
animations are off) around the asking window or the whole screen, and leaves it out of screenshots and films like other screen
overlays.

**How sound is played is changed while PipeWire runs**, never by a file of its own and never by restarting it. What was chosen
lies under `[sound]` in the settings file, and `vde-panel`, which is always there, holds PipeWire to it (`tuning.rs` of
`vde-status`): the rates and the buffer in the `settings` metadata, resampling on each node, the bits and rate of a device on
its ALSA node, and a program's own resampling on every stream it has, playing or recording, with its own rate and buffer for all
sound while one of them runs and three seconds after, as a change of either stops its stream for a moment. Mono audio
(`[ease.hearing] mono`) is held the same way through WirePlumber's `sm-settings` metadata (`node.features.audio.mono`, type
`Spa:String:JSON`, subject 0), noting what was there before in `settings` metadata and restoring it once turned off, and doing
nothing where `sm-settings` is absent. Audio balance (`[ease.hearing] balance`, -100 to 100) is held on the default sink by
`Mixer` in `vde-status`: the quieter side is scaled down by the channel map while the louder side and middle channels keep their
volume, single-channel sinks are left alone, changes of volume including through zero keep the balance, and nothing is sent while
it sits in the middle. A stream that only
meters a level (`stream.monitor`, `resample.peaks`) or is half of a loopback is nobody's. What was there before is noted in that metadata, so that it lives just as long as PipeWire does,
and comes back once a choice is as usual again. With nothing chosen it lets go of PipeWire and waits for a choice, unless headphones of Apple are joined. The settings watch the graph only while that part of the page is unfolded.

**The codec of a Bluetooth device is chosen on the device, not on its nodes**, which go and come again when it changes, so it is
kept under the `device.name` of the device. VDE binds only the devices of `bluez5`, reads the codecs each offers now from its
`PropInfo` and sets one by its `Props`. Only an offered one is set, once for a device and what it offers, so a device that answers
with another is not asked again and again; where the offer changes, as between music and calls, it is set anew. The codec before
is noted like any other knob and comes back once it is offered. A codec the settings file names and VDE does not know counts as
none, and stays in the file as long as something else is set for that device.

**Headphones of Apple that offer AAC are given it where no codec is chosen**, as SBC is what PipeWire may pick or WirePlumber remember for
them and sounds worse. Whenever such a device stands on SBC or SBC-XQ, AAC is set again, by its `Props` like any codec: that moves the card
to another profile and WirePlumber remembers that one. Nothing is polled. After three tries within a minute the device is let be until it
connects anew or offers something else. A codec a person chose wins, SBC among them, and a card that is off or in a profile for calls offers
no AAC and is left alone. The tuner knows such a device by its `device.vendor.id`; the panel, which knows its maker or that it speaks AAP, only keeps the tuner at PipeWire while one is joined.

**Headphones that tell of themselves are spoken with by `vde-buds`**, which knows their protocol (Apple's AAP) as a state machine over packets: it opens no socket, bounds
every length, and a broken packet changes nothing. AirPods and some Beats name the service by its UUID. `buds.rs` of `vde-status` registers as the client of that UUID with BlueZ once such a device
is connected, and BlueZ finds the L2CAP channel over SDP and hands the open socket over, so it takes neither root, nor `unsafe`, nor another Bluetooth daemon. A UUID can be registered only
once on the whole system, so the panel holds the line and tells the settings over `vde.Buds1` on the session bus, where a mode is chosen with `Choose` and another
setting of the headphones with `Set`, by its identifier. What is asked for is sent in order, and of what waits only the newest of each setting. A device is tried five times for
each time it connects, ever less often. A mode or a setting stands where it was wished until the device says what it took. Without an answer for three seconds a mode goes back,
and a setting stays as it was wished, since not every one is said to be answered for (conversation awareness is not). A setting is offered only where the device tells of it. A mode is offered only where the device tells of one: adaptive where it tells how strong that is, and off where it
does not forbid it. Ears are told as the leading bud and the other one, and the bud that comes first among the batteries is taken for the one that leads.

**What headphones leave to the host, the panel does** (`worn.rs` of `vde-panel`), so it happens with no settings window open. Headphones that hear
somebody speak let the outside in by themselves but leave the volume alone, so the sound of their output is turned down and back up, unless
somebody moved it meanwhile. A bud taken out pauses what plays over those headphones, and it goes on once as many are in again as were, only if
the panel paused it and the sound still goes to them. This is on until the device's page says otherwise, and is kept beside its codec
(`pause-when-taken-out`). Only the first seat does either.

**Screens are arranged in a draft.** What is dragged, or moved with the arrows, in the picture of the settings changes that draft alone, one screen after
another, until Apply writes all places in one change. Then the same question is asked as after a new resolution, and what nobody says yes to goes back
(`Screen::may_not_be_seen_as`, `Trial`). The draft is dropped where a screen comes, goes or gets another size, and as the page is left. A screen in the hand
is where the hand is and is drawn to edges and lines that are near (`arranging.rs`); where it will land is marked.

**Screens always hang together.** `mended` of `vde-core` takes the places that were wished and gives the nearest ones without an overlap and without a gap a pointer cannot
cross: one that grew pushes the others on to the side they were, and those apart are moved up, all that touch as one. A corner alone is no way across. The
picture in the settings and the compositor (`stood`) ask the same function, so what is shown is what comes. What is written stays as it was wished, so a screen that was unplugged or turned
off between two others stands between them again once it is back.

**A screen can show the same as another**, for talks or a television, and is then no part of the desktop: the shell does not know it,
so no window, bar or `wl_output` is on it. Each `Monitor` has a `Stage` that says whose desktop it shows, at which scale and where on
it, and what is laid on that desktop is drawn a second time for it, in its own pixels, rate, colours and turn. So nothing is copied,
letters stay sharp on a larger screen, the pointer keeps its plane, and a game that fills a screen of the same size is shown there as
it is. What does not fit its shape is black. When the other screen is unplugged it is a screen of its own again, and a session counts
as locked only once such a screen shows the lock too. Super+P asks what a second screen shows (`vde-settings --second-screen`): the
compositor tells the panel, which starts it, and pressed again it goes on by one. The first screen is the built-in one or else the
main one, and turning it off is taken back like any change that may leave nothing to see.

**The brightness of every screen is changed the same way**, by quick settings, which have a slider for each, and by the keys, which
change all of them. `Lights` of `vde-status` keeps them in one thread for the whole panel. A built-in screen goes through logind. One
on a cable is asked and told over its own wires (DDC/CI, `ddc.rs`), which takes some 50 ms each time, so screens are spoken to at
once and only the latest of what a slider says is sent. Over DisplayPort the bus lies in the folder of the connector, and only for
HDMI and DVI is it the one `ddc` leads to. They are asked how bright they are when one is plugged in and when quick settings open,
never in between. Only screens VDE shows something on count, so VDE in a window leaves the monitors to the desktop around it. The
package lets whoever sits at the machine use these wires (`vde-monitors.rules`), as `ddcutil` does.

**A window fits the screen it is on.** One that reaches past its screen, because that was made smaller, is scaled more or gave way to
another, lies on it whole again and shrinks where it has to. `Away` remembers where it was and how large, so it goes back with the
screen unless someone moved or resized it meanwhile.

**A screen that may have gone black goes back by itself.** The settings write how the screens were beside the settings before they
change what might not be seen, and start a program of its own that asks whether to keep it. It needs neither the settings nor an
answer: after fifteen seconds without one it puts everything back, and so does the compositor as it starts, should the machine have
been turned off meanwhile.

**Folders, kinds of files and devices have icons of our own**, a theme called `VDE` (and `VDE-Light`, which has its own papers and shares the rest). `cargo xtask pack` and
`vm` lay it out from `crates/vde-programs/assets/theme`, where `names` says which icon names each drawing answers to; every program can read it, and GTK, Qt and X11
programs are told its name. Our own programs replace the colors of its folders by shades of the accent, or of the color that was chosen for folders (`own_theme.rs`), and draw each size from what was fitted to it.
**Icons of programs are Papirus's** where nobody chose others, with Breeze and Adwaita behind it. A program the pack knows only by another name than its own, as those of JetBrains and AppImages are, is looked for by
what is left of its name without what makes it unlike others. Only the folders of a pack that hold the wanted size are read. The signs
VDE draws itself are Phosphor's, drawn anew for every size, and in bold where they are so small that thin lines would go grey.

**A program that draws no frame of its own is given ours.** Over `xdg-decoration` it leaves its title bar to the compositor, which draws
it from the same parts the toolkit draws its own bars from (`vde-widgets`), so that both look alike, and leads, enlarges and closes
the window by it. To the desktop the bar is part of the window, whatever is above, beside or taken of it; only the program is
told the size of what is left to it. Any window that is seen whole and up to its edges, with or without such a bar, has its corners cut round, a
shadow and edges to resize it by, but for one that is maximized. One that was put on a part of the screen keeps its corners, its line and its shadow, and is resized by the line between it and its neighbour. All of that is laid down beside the pictures of the window, moves
with them, and is drawn in the same pass, by what each stroke is told of the window it is cut by. What a bar shows is worked out once for each change.
Icons are found by `vde-launcher` (`vde_icons_v1`), as the compositor reads no pictures itself. A window that gives an icon of its own over `xdg-toplevel-icon-v1`, by name or by pixels, wears it on its title bar, on its button in the panel and in the list of Alt+Tab in place of its program's; a last-resort icon such as X11's counts only where the program has none (`WindowIcon::chosen` in `vde-wayland`).
Double, middle and right clicks on the empty part of a title bar follow `[windows] double-click`, `middle-click` and `right-click` on both compositor-drawn
bars and `vde-toolkit`'s own bars (using `vde_window_actions_v1::send_behind` and `toggle_on_top`, offered to every client for its own windows alone); `vde-portal` hands
the choices over in `org.gnome.desktop.wm.preferences` (`action-double-click-titlebar`, `action-middle-click-titlebar` and
`action-right-click-titlebar`).
**The pointers of VDE are drawn from its own files** by `vde-pointers`, which lays them down as a theme (`VDE`) that every program can read, in ten
sizes with none stretched between them. It runs when a package or the virtual machine is made, never in a session. A pointer that moves is
drawn step by step on the pointer's plane, and the compositor wakes for it only while it is seen.

**VDE's own programs carry their icons with them** (`own_icons` in `vde-programs`), so they look the same in every icon theme. Each has a drawing fitted to 16, 20, 24 and 32 pixels and a whole one, and what is lilac in them takes the accent. They reach the screen as drawings (`Picture::of_a_drawing`): `vde-render` draws them anew at the very size they are shown, and a side within two pixels of a fitted one becomes that one. Any other small picture is shrunk by the average of what it covers before it is sent to the graphics card (`Sent` in `pictures.rs`), once for every size, as sampling alone would drop most of its lines. The package puts the same files into `hicolor` for other desktops.

**Programs of others wear our colours and keep their own style.** `vde-portal` writes them down for the session alone, in a folder beside
its display that goes with it: a `kdeglobals` for Qt and KDE's programs whose colours cannot be overruled, and a theme for GTK 3 that lies
over Adwaita. What `vde-session` starts looks into that folder before the ones of the machine (`XDG_CONFIG_DIRS`,
`XDG_DATA_DIRS`), and so does what systemd and the bus start: they are told when the desktop begins, and told what they knew before once it ends,
so that another desktop never meets it. The files a person keeps for
KDE and GTK are neither read nor changed. Programs that are open follow a change at once: KDE's by its signal, GTK's by the portal, which
names a theme after what is in it, as GTK reads one of the same name only once.

**The menu of a window is the panel's**, wherever it opens. A title bar asks the compositor for it, which tells the panel nearest to it
which window and where, and the popup of the panel is put there. What it offers is asked of the compositor, but for the picture of
the window, which `vde-shot` takes of the window alone, whatever lies over it.
So is the menu of the bare desktop, which a right click beside all windows asks for: it stands above them, and is there whatever
program draws the wallpaper. A wallpaper of another kind (`wlr-layer-shell`) hears the click itself.

**The task manager is `vde-tasks` unless another is chosen.** Where it is missing it is an installed one that names itself `Monitor` and `System`, else
`btop`, `htop` or `top` in the person's terminal, or the one chosen among the default programs (`task-manager` in the settings).
The panel looks for them where it looks for icons, never where it draws. Ctrl+Shift+Esc reaches the panel as the keys of any
program do, by the knobs, under the name `vde:task-manager`.

**An icon at the end of the panel is shown always, behind the arrow or never**, a program's and one of our own alike, by a name of
its own in the settings (`put-away`, `never-shown`, `icon-order`). One that is dragged, by the pointer or a finger, is taken out of and put behind the arrow as
it goes, and written down once it is let go. One of our own keeps its place among the others and is only put behind the arrow or taken out. Only the panel sees which programs have an icon, so it keeps their names and pictures
in the state folder (`taskbar-icons`), where `vde-settings` reads them while they are not running.

**What a program is in the middle of is told on the session bus for as long as it lasts** (`ongoing.rs` of `vde-status`). There is
no service that keeps it: whoever is at work owns a name of its own, `vde.Ongoing1.p<PID>`, answers what goes on, how far it is and
whether it can be stopped, and says when that changed, at most four times a second. The name is given up once all is done, and is
gone with a program that fails, so nothing is ever left standing. Work that is done within 0.4 seconds is not told at all. While
something is told, logind is held back from sleeping by itself and from turning off (`idle:shutdown`).

The panel listens to these names, shows how far all of it is beside a curve of how fast it goes (`pace.rs`), and a leaf with each and its "Stop". Work of `vde-files`
goes through a `Line` (`behind.rs`), which leads to its window for as long as there is one, and else to what is kept behind it: a
process without a window stays for as long as somebody holds a `Stay` of its house. The next window takes up what goes on. What
needs an answer is kept until the notice about it is pressed or put away. What was done meanwhile is what the next window
undoes. Cut files that were brought are let go of by whichever window cut them, which takes its own offer back, as it need not
have the keys for that. Copying begins at once, and what there is to copy is
weighed beside it, so how far it is comes a moment later.

**Nothing is cut off by leaving.** The start menu and the launcher ask about what is not finished before logging out, restarting and
turning off, and `Ending::once_nothing_goes_on` stops it and waits for it to be cleared away before anything is closed. What cannot
be stopped halfway, such as formatting, keeps the session open. A copy that is cut off all the same, by a power cut, leaves no half
file under a real name, since each is written beside its place and renamed once it is whole.

**Drives that can be taken out have an icon while there are any** (`plugged.rs` of `vde-panel`). "Take out" closes every part of the
drive and turns it off (`Drives::take_out`), and says that it can be pulled out only once UDisks has written everything. While the
leaf is open, and only then, the counters of the kernel for each drive are read, which tell that something is written to it.

**The panel is arranged on its page in the settings, and nowhere else** (`pages/panel` of `vde-settings`). The page shows the bar over the wallpaper: an `Element::Model`, which lays out and draws
the same `Dock` as the panel with a measure of its own, so that it can never look otherwise. What is on it and how it is written comes from `vde-taskbar`, which both use. Each item is a block: one that is
carried is moved in a copy of the settings, and what is left of the bar by more than 24 is off it. It is written down once it is let go. Arrows move the block with the keys, Delete removes it. Each change of the page can be taken back
for as long as nobody else changed the panel. On the bar itself only the buttons of apps and the icons of the tray are dragged. A right click on an item leads to the page with that item chosen
(`--window` with its key, `Chosen`).

**The start menu is arranged the same way** (`pages/start` of `vde-settings`). `vde-start` lays out the whole menu for both, from the settings and what it is given: the panel gives it what every item does
(`Hands`), the page gives it hands that only choose and carry. The page shows it in the same `Element::Model`, whose `leaf` stands on the bar as the real one does. What is carried is a `Placed`, in
a row or a grid, and `carry` of `vde-start` changes the settings for both. Older files with `lists` and `most-used` are read once more and written anew (`start.rs` of `vde-config`).

**A leaf that grows out of the panel** (`App::grows_out_of_the_bar`) is anchored to the whole thickness of the panel, and by that the compositor knows that it may reach into the corner of the screen; every other
popup of a panel keeps 6 away. Its card is cut at the sides that touch (`Joined`), the line of the panel is left out below it, the blur behind it has square corners there, and no style of movement draws it
over the panel.

**No item of the panel is lost by what somebody did not say** (`taskbar.rs` of `vde-config`). The settings keep an order, `panel.parts`, and apart from it what the person took off,
`panel.removed`. `Panel::items` puts back whatever is in neither, at its usual place: an order that was cut short, one an older version wrote and a name nobody knows take nothing away. A change is
made to the settings as they are at that moment, never to an order that was held since before. In a file without `removed`, what its order leaves out was taken off by hand, except for the items
that came later.

**Where a window lies is told in shares of its screen** (`lies` of `vde_window_v1`, version 9), for the maps of the desktops. It is told once a window is let go of, not while it is moved.

**What the start menu, quick settings and the side of Files show is a list in the settings** (`menus.rs` of `vde-config`): what is in it is shown, in
that order, and what is missing is not. A list that names something twice, or nothing that is known, is read as if it did not. Each is changed on
the spot and in Settings, by the same rows (`Sheet::in_order`, `Sheet::some_of`).

**The layout of the keys is the compositor's.** It tells whoever watches the windows which one is in use (`layout` of `vde_windows_v1`) and is asked for
another by number (`use_layout` of `vde_shell_v1`). That goes through the same state of the keys as a key that changes it, so programs hear it
the same way. The panel shows it only where there are two.

**What moves comes from where it belongs.** The panel says where the button of each window lies on it, and a window put away
shrinks into that and comes back out of it, also where the only panel stands on another screen. One without a button shrinks a
little and fades where it stands. The place a dragged window would take grows out of the window, glides from one to the
next and is gone while the window glides there. An overlay covers a whole screen and says where its card lies, so that only the
card is seen to grow, from the point that was clicked or from the edge it is at; nothing in it moves by itself then.

**A window that stays on top** is above all that do not, those that fill the screen among them. Which one is typed into has nothing
to do with it.

**All windows are seen at once from above**: beside one another, made smaller, live, with the desktops in a row over them. The
compositor draws that itself from the pictures it has, so that no program draws anything for it and none knows of it; where windows
lie does not change. How they are spread is worked out anew for every picture, which keeps up with windows that come and go
meanwhile, and those that stay glide to where they lie next. Each has its icon and title below it, which the compositor writes as it
writes title bars, and those put away are among them, paler. A click or the keys take one, the cross on its corner or the middle
button asks it to close, and one dragged onto a desktop goes there. Four fingers up open it and once more the
menu, four fingers down leave. Enter takes the window that is chosen, Tab goes through them, Delete closes one, the wheel goes through the desktops, and
what is typed goes on in the search of the launcher. No key that leaves it reaches the window below.

**A window that is let go keeps its title bar in reach.** While it is carried nothing holds it back. Once the button, finger or
pen is let go, a floating window whose title bar lies above or below the free part of its screen glides back into it, and one of
which less than four times the bar's height is left on any screen at its side is pulled that far in (`with_its_bar_in_reach` in
`vde-wm`), whether carried by its bar or torn off as a tab (`xdg-toplevel-drag`) and left floating. A window without a bar of ours is held by a strip as high at its top. Sizing by the upper edge stops at the top of the
free part.

**A new window opens in the middle**, and where another of the same desktop begins there already, a title bar further down and to the
right, until the screen ends; then from its top left corner on (`Desktop::place_for`).

**The signs of the panel are one half of a plate**, the bell and the clock the other. It opens one surface with what plays, a tile for each radio, the night light and do not disturb,
the loudness, the brightness, who is using the microphone and the battery. A tile is there only for what the computer has, and
`vde-connections` gives the pages behind them, which are turned to within that surface. Aeroplane mode switches the radios one by
one through NetworkManager and BlueZ and keeps in `$XDG_STATE_HOME/vde/aeroplane` which of them were on, so that the same ones
come back, after a restart too.

**What plays is told by the players themselves** (`org.mpris.MediaPlayer2`), at the top of that surface and in a small capsule
of the panel. They are asked at once, each on a thread of its own and no more of them than are shown, so one that hangs holds up
nothing: it is shown once it answers, one that did not is left for ever longer, and a press is sent without waiting for an
answer. The keys of a keyboard for it go to the one that plays, or to one that paused. A position is never asked for again
and again: it is worked out from what was last told and the time since, and drawn once a second only while it is in sight. A cover
is shown where it lies in a file of bounded size in the places such files are written to; none is fetched from the network.

**Notifications close up instead of jumping** (`Element::Pile`). Where a card lies is told from the end the pile grows from, so a surface that grows or
shrinks at its other end moves none of them (`GrowsFrom`). It grows at once for a card that comes, and gets smaller only once all of them rest.
Quiet hours (`[notifications.quiet-hours]`, evaluated by `QuietSchedule` in `vde-dates`) silence non-urgent notices on a schedule that may
cross midnight on the day it begins, woken by a single `CLOCK_REALTIME` `timerfd` with `TFD_TIMER_CANCEL_ON_SET` and `ZoneWatch` without
ticking. Turning "Do not disturb" off by hand during quiet hours suppresses them until the current span ends (`vde.Notifications1::SuppressQuietUntil`,
read back by `QuietSuppressedUntil` when the panel reconnects and re-sent if the service restarts),
turning it on by hand outlives them, and both the quick settings tile and the notification calendar show when quiet hours end.

**Emblems of programs lie in the panel** (`StatusNotifierItem`), which is also the watcher they ask for. Each program's is spoken with
by a thread of its own, which waits two seconds at most for any answer, so one that hangs holds up its own alone, and no more
than 64 are taken. A picture far larger than an icon is made small as it comes. Their menus are read before they are asked for, so that one opens at once;
opening it tells the program, whose changes are seen as they come. An emblem that has only a menu opens it by either button.
One that is put away is known by its `Id`, lies behind an arrow and comes out by itself while it asks to be seen.

**A program tells how far it is and how much is unread** by the signal of `com.canonical.Unity.LauncherEntry`. It is shown on the
tile of the program that is named. A share is kept in whole percent, so that a program that tells of every byte does not have
the bar drawn for each, and all of it is forgotten when the program goes.

**Windows are spread over several desktops**, as many as the settings say. Which one a window is on is told by the head of its
family, and a window can be on all of them. All screens go from one to the next together, by Super, Ctrl and an arrow, four
fingers or a click in the panel. What is brought up brings the person to its desktop. What only asks to be seen marks its desktop
instead. Panels of any kind hear of them over `ext-workspace-v1`, and VDE's own over `vde-shell-v1`.
Where the settings say so each screen goes to another desktop alone. The numbers are the same on all, `Desktop` knows which one each screen shows,
and a window that is seen stays seen when it comes to another screen: it takes on the desktop that is shown there. The keys go by the
screen the pointer is on, or by that of the window they take along, and `ext-workspace-v1` gets a group for each screen.

**There is one panel, or one on every screen.** All of them live in one process as a `Crew`. What only one may do, such as
turning the sound with a key, asking about a hung program or answering Bluetooth pairing from outside, the first of them
does, and the start menu opens on the one whose screen is in use. A button is dragged to another place with `shuffled`: the toolkit says only where it was taken, and
the panel keeps the order of what is pinned once it is let go.

**Windows go by the rules of the person** (`rules` in the settings, `ruling.rs`). A rule names a program, a part of a title and a kind of window, and
says some of what may be said of a window; the later of two has the last word on what both say. What all rules together say of a window is worked out when
it is called something else, belongs to another or the rules change, never while it is drawn. How it opens is settled before it is told its first size, so that
its first picture is right. A window kept from captures is black in every picture and film that leaves the compositor, with its title, its menus and the
small pictures of it. A window that gets all keys gives them back by the keys that always do that.
The menu of its title bar turns that on and off, which writes the rule for all windows of the program and shows what the compositor says of it. Where a rule for
one title or kind of window decides, the page of rules opens instead.
Where windows are arranged, one that opens as normal by its rule floats, until it is put among the others by hand, and one that its rule keeps on all
desktops floats for as long as it does. A half or a quarter of the screen means nothing there: such a window takes a place where there is room, like any other.

The page of the settings changes the rules where they are written: each rule keeps its own table, so that what a person wrote beside it, and keys the page
does not know, stay with it. The settings are a helper and no part of the shell, so they learn of the open windows through `vde_lookout_v1`. Begun by hand from a
terminal they are a program like any other, which is not offered it: the page then says so and offers no window to pick. "Pick a window" is a
second run of them (`vde-settings --pick-window`) that lies over every screen and prints the identifier of the window that is clicked; the settings step aside
for it and come back however it ends. It ends by itself after two minutes, or once the settings are gone.

**What moves is only drawn as if it moved** (`moving.rs`). Whenever something changes, who was on the screen is
held against who is now, and the difference takes a short way: from where it was seen last to where it lies. Where
it lies is settled at once, and clicks and keys go by that, so motion costs no waiting. The way is a `Course` (`springs.rs`): each edge, the
opacity and what is cut off at each side is a spring of its own, worked out from the time alone, so that a slow and a quick screen show the same and
one that turns back starts where it is, as fast as it is. `styles.rs` holds nothing but the numbers: for each style and each case where a thing
comes from and by which springs. What is cut is measured from outside its shadow, so that a card shows its shadow as soon as its edge is there, and a leaf
of the panel knows the button it hangs on (`Hinge`) from the rectangle its popup was placed by. A program that is gone keeps
its last picture until it has faded. So does a window that gets another size: its pieces from before (`Placed::is_former`) leave above it like those of a window
that closed, drawn with the picture that `Graphics` kept back when one of another size came in its place. A window that grows or shrinks on its screen
is seen on no other meanwhile (`Course::within`), until a hand carries it: then it is seen wherever it is carried. Under the hand nothing moves by itself, a screen is not lent to a game while
something moves on it, and a locked screen shows nothing that was still leaving. The first and the last eighth of a fade are left out (`Look::is_seen_by`), as a
spring creeps towards its end and what lies below would shine through for as long.

**One connection is heard by many threads**, one for each screen and each who waits. Whoever hears
says so first and looks at what has come afterwards (`Queue` in `vde-wayland`): the other way round
an answer another thread reads in between is never seen, and the program waits for good. The calls
of `wayland-client` that wait do it the other way round and are not used.

**What the panel shows is the person's choice.** Its parts, their order, its edge and thickness come from the
settings, and so does whether windows are shown by name or by the icons of their programs, and stacked or not. A
program is known by its desktop entry, so that one kept on the panel and its windows share a button. The menu of
that button offers what the entry offers (`Desktop Action`), as the start menu does, such as a private window of a browser. Icons that were found are
kept for the other panels and for one that opens anew at another edge.
It lies on the first screen, or on the one that is named once that one is there. Days and times are written by `vde-dates` as
`LC_TIME` has it, wherever they are told. Where a week or month is laid out — the calendar of the panel, the days of the quiet hours and the weekly download
schedule — `vde-dates` begins the week on `[time] week-begins` (`Dates::beginning_on`), falling back to `LC_TIME` when unset.

**Programs are chosen from a menu or by a search**, whichever the person has the Super key open. The menu is a leaf of
the panel, and the search is `vde-launcher`. The compositor asks for the one that is wanted, and for the other where
there is none. The menu has two panes: programs, which are the pinned ones or all, and beside them the files that were used last and the
places of one's own. It finds programs, pages of the settings and files of one's own. What was used last is read by `lately.rs` of `vde-search` from
`recently-used.xbel`, which other programs write as well, and from what is newest in one's own folders. `open` of `vde-programs` notes there what it opens (`recent_files.rs`): what
others said of a file stays, a list that cannot be read is left alone, and nothing is noted while the person does not want it. Files are walked anew for each thing typed, on a thread of their own that gives up once more is typed, no further than a
few folders down and for less than half a second, never through a link. What rises from its foot lies inside the menu, as a menu of its own
would close it.

**An icon is shown as it was drawn for its size.** Themes draw a small icon anew instead of shrinking the large one, so what is shown small is
asked for in each size it is shown in (`drawn_for` of `vde-programs`), on the thread that reads, and only a size nobody asked for is made from the
largest.

**The panel waits for no disk while it draws or is pressed.** What was used, the settings a new program is told and the token it
comes to the front with are read on the thread that starts it, and the start menu opens with what it knew and is told the rest.

**A window is there before the disk has answered.** The only file read for the first picture is that of the settings, which says how
it looks. The kinds of files, how folders are sorted, fonts, themes, layouts and screens are read by threads and shown as they come.

**The launcher waits with everything ready**, and is asked for by the Super key alone. What is typed
before it is shown is kept and typed into it, and is lost if it never comes: it is never typed into the window
below. Its key closes it again, and the key of another one, such as that of the emoji or of the clipboard, puts that one
in its place: the compositor remembers which of them asked for what is open.

**What is started for the person is nobody's child.** `vde-programs` starts every program that is not one of VDE's two
applications through `setsid --fork`, so it loses its parent at once. It is no part of the shell, and no program of
VDE stands above it that could make a helper of it.

Between the two stands `vde-begin`, which asks the systemd of the person for a scope named after the application
(`app-VDE-<application>-….scope`) and lets the program go on in it. By that scope portals know who asks, lists of
processes put together what belongs together, and what the kernel or systemd ends for want of memory is that application alone. The scope
ends with the session. Without systemd, or if it does not answer within half a second, the program starts all the same.
Where a script is begun, its name is noted on the scope as an attribute the kernel keeps (`user.vde.script`), before the program runs (`begun.rs` in `vde-kin`).

**An app that cannot start says so.** `vde-begin` runs the program as its child and sleeps until it ends, for five seconds at most. Then it leaves, and the program is nobody's
child from there on. It asks for the bus while the child is made, so this costs no time. If the program ended with 126 or 127 in that time, the reason is looked for in the files and not in what the program
wrote, which still goes to the journal untouched: the program behind a wrapper (`behind.rs` in `vde-kin`), whether it is for this processor, whether its loader and
its interpreter are there, and what the loader of glibc lists as missing (as `ldd` asks it, which never runs the program). Only a reason that is found is told, in one notification, as
`pkexec` and others end with the same numbers when somebody says no. The package of a library is named where the files of `pacman -F` or `pkgfile` are on the disk already.
What is known before anything runs (no such program, not marked as executable) is an error of `vde-programs` and is said where the app was opened.

**Keys go to one program**, that of the highest window, and to nobody while another console is shown. What was
copied is offered to that program alone, and only it can copy. Its text goes from one program to the other
without passing through the compositor.

**Bars and launchers of others are placed like VDE's own.** `wlr-layer-shell-v1` is offered to every program outside a
sandbox unless that was turned off, and what it places goes through the same rules as the panel. Panels and docks of
others may also list, raise, minimize, maximize, fill the screen with and close windows over
`wlr-foreign-toplevel-management-v1`, outside sandboxes and while the session is unlocked. Only VDE's own protocol is
kept to the parts of the session.

**Screens and windows are captured without holding anything up.** `ext-image-copy-capture-v1` and
`wlr-screencopy-v1` have the GPU draw the scene once more, straight into the memory the program brought, or into
memory of the compositor's that is copied once it is done. A frame of the screen never waits for either. The first picture of any capture shows
everything at rest and nothing that is on its way out, so no menu is caught fading; a film goes on as the screen moves.

**A state counts as seen only once its picture was handed over.** One that is under way counts meanwhile, so that no state is
taken twice. Where it fails, is dropped or its frame is given up, it counts no more, and who asks next is given it at once. That is
told by the picture itself (`UnderWay` in `capture.rs`), which is lost when it goes away unhanded, so no path that refuses or drops
one has to say so.

`ext-image-copy-capture-v1` offers ten-bit buffers (`XR30`, `AR30`) beside eight-bit ones in shared memory and dma-buf;
a program that asks for nothing else gets sRGB in every format it picks, with HDR windows rolled off by BT.2390 and
white as bright as on any screen. A turned screen is given upright over this one, which says so with every frame
(`Transform::Normal`), and the way the screen itself lies over `wlr-screencopy-v1`, whose buffer is as large as the screen's
own mode: programs such as `grim` take such a frame to lie as the screen is driven and stand it upright by the
`wl_output.transform` they were told, so an upright one would be turned once too often. The region such a program asks for
is still given in the upright places it knows, and only the picture of it is turned. VDE's own helpers
(`vde_film_colours_v1`) are told the light and corners of the screen where what is filmed lies whenever they change, are
offered red-first half floats (`XB4H`) as well, and may ask for pictures straight from the working space in sRGB, PQ in
BT.2020 or unclamped linear light with BT.709, Display P3 or BT.2020 corners. Each session keeps an easel of its own for its
size, depth and colours, so two programs filming one screen in different colours never get in each other's way and keep
their own damage. Night light, colours for weak eyes and the magnifier stay out of captures, and a window is captured whole
even where others cover it. The pointer can be captured apart (`create_pointer_cursor_session`): the program is told where
it is in what it captures, where its tip is, and when it comes and goes, and gets a picture of it that one can see through
each time it looks different. Programs outside sandboxes are offered both capture protocols, unless the person or the
administrator turned that off.

**A program sees the screen once the person said yes** (`leaves.rs`). The first time one that is not VDE's own wants a picture, the
compositor tells `vde-portal` its process (`vde_captures_v1`), and goes on: the program is told neither a size nor a refusal
until the answer is there, so it waits and the desktop does not. `vde-portal` knows by the settings who was answered for before, or has
`vde-consent` ask. A yes holds as long as the program is connected, or for good (`[captures.programs]`), and is taken back
under Security, which ends what is filmed at that moment. A program that was refused three times is refused for good. While nobody is there to answer,
nobody sees anything. A program is known by the file it runs from, a Flatpak by its name. This stops a look in passing, and
not a program that means harm: one without a sandbox could change the settings.

Three pictures within two seconds of each other are a film over `wlr-screencopy-v1`, until two seconds after the last. Over
`ext-image-copy-capture-v1` it is whoever waits for a change after a first picture, until they let go. The panel shows it and for how long.
Whoever films over the older one and is stopped there gets no more pictures until it is started anew.

**A film keeps the pace it was asked for on any screen** (`Pace` in `vde-wayland`). Pictures are due on a grid of their own, and each is asked for a
little less than half a step before it is due, so that a screen of 144 Hz gives 60 a second and not the 48 that waiting from picture to picture comes to.
Each carries the time the screen showed it, not when it was handed over.

**A film is coded by the graphics card where it can.** `vde-film` takes pictures of a screen or a window as `vde-cast` does, straight into memory of
the GPU, parts them into light and colour with a shader (`film.slang`) and has the card write H.264 over Vulkan Video (`filming` in
`vde-vk`), so that a film costs the processor next to nothing and no picture is copied by it. A still screen is written down once a second.
The same pass (`filming/pass.rs`) makes the films `vde-cast` hands to other programs' encoders, NV12 through one entry of the shader and
P010 through another. A test holds the very numbers `vde-film` is given, so a change made for the one shows in the other.
A picture too large for its film is averaged in light and written by its curve again, as a screen averages one that is made
smaller: its texels are decoded by the curve of the film they go into, sRGB for NV12 and PQ for P010. Mixed by their numbers,
black and white rows by turns would come out with 21 parts in a hundred of the light of white and not half. A picture filmed at
its own size is sampled as it stands.
What the computer plays and what the microphone hears are laid over each other by the clock the pictures go by, and coded in Opus.
**A part across screens is filmed from each of them.** `vde-film` takes pictures of every screen the part touches, as of one, and
the card copies each one's share into one picture (`filming/together.rs`), scaled where that screen is sparser than the film,
which is coded as any other. Where no screen is it is black. All screens are asked on one grid of due times, so the film goes
as quick as the quickest of them up to 60, and a screen that did not change stays as it was last laid. A picture is written once
every screen that was asked has answered, or half a step after the first did. It costs what filming each of the screens does but
the coding of one: every screen draws its scene once more for each picture, and the copies take a third of a millisecond for
2560 by 1440 beside 1920 by 1080. Each screen frames its own share.
**A film goes through shared memory where the two cards share none of their own** (`sheets.rs` of `vde-film`). `vde-film` keeps the GPU it
opened first, and each of its screens decides for itself: memory of that card where the one that draws takes a layout of it, else
shared memory. It decides again whenever the session tells what it takes, so a window that comes back to the first card's screen is
taken by the card again. A picture is read out of shared memory only once it was handed over, and is brought up to the card with the same
commands that part it or lay it beside others (`Sheet::fill` in `vde-vk`), so that nothing waits for the card once more, and it
comes out in the very numbers memory of the card does. Where the processor codes the film it goes up to the card and back all the same,
as the card is what parts it. A card that named a layout and refuses the memory twice in a row, or for which none can be lent, is
given shared memory from then on, which is said once. After each picture that failed the session is begun anew: first after
30 ms, then ever later up to a second, so a card that gives nothing neither ends the film nor is asked without rest.
On a Radeon RX 9070 XT a picture of 2560 by 1440 takes the compositor 1.9 ms this way and not 0.2, and the film 1.4 ms more; one of
3840 by 2160 4.8 ms and not 0.4, and 4.7 ms more (`what_a_picture_that_comes_through_shared_memory_costs` in `vde-render`).

`vde-reel` writes the MP4 in parts of a second, so that a film cut off by a crash still plays; at the end one table of the whole
is added and the head of the file overwritten, after which it is a plain MP4. `vde-shot` puts new films into `[captures] recordings` when
set, falling back to `Videos/Screencasts` and saying so in the finished "Recording saved" notice when that folder is missing, read-only or full. The film ends when its sign on the panel or "Stop" on its control is clicked, when the
shortcut is struck again, which knocks at the socket `vde-film` opens, or when the screen is gone.
A part of the screen that is filmed has a frame around it (`vde_film_frames_v1`, offered to VDE's own programs), which the compositor draws onto the screen only and into no
picture that is taken, so it is not in the film even where the part reaches the edge. A whole screen has none, so that what fills it is still shown as it is.
A window that is clicked is filmed for itself, wherever it goes and whatever lies above it, until its frame is changed by hand. The film keeps the size it began
with: a larger window is made smaller, a smaller one lies in the middle on black. Its frame goes along with it, and is not seen while another window covers it.

**What is recorded and what is shared are told apart** (`shell/films.rs`). `vde-film` and `vde-cast` say over the connection they take pictures with what these
are for (`get_film` of `vde_film_frames_v1`): a recording of our own, or a share and the name of the app, which `vde-portal` hands to `vde-cast` with `--for`. Clients of one process that say
the same are one film, as a part across screens is taken over several connections. Who says nothing, such as a program that captures by itself, is a share under the name the settings know it by.
The panel hears each of them by `vde_films_v1`, with the time of a recording only as it begins, pauses or goes on, and ends one without the others: a recording is asked to end and writes its
file out, of a share the capture sessions are stopped. `stop_films` of `vde_shell_v1` still ends everything at once, for a panel that is older than the compositor.

**The control of a recording is drawn by the compositor** (`shell/controls.rs`, `titles/control.rs`), after the corners around what is recorded and for the screen alone, so it is in no picture that
is taken, needs no window, never gets the keys and goes along with a recorded window in the same picture. A press on it is taken before any menu, window or program hears of it. `vde-film` says where
it records and how long it has (`vde_film_v1`), and is asked to pause, to go on and to stop. As the time changes only the screen with the control is drawn, in which nothing but its digits is
new, and who films is given nothing for it. While it rests no pictures are taken, and what is heard is left out with it (`Sound::rests`). Over a window that fills the screen it goes altogether once it is
calm, so that the window is shown as it is again, and comes back when the pointer is at its place.
It tells the size of the film and what is heard: `vde-film` says over `vde_film_v1` which of the two it hears (`hears`), once a second how large the file is (`grows`) and, only between `measure` 1 and 0, how loud the microphone
was (`is_as_loud_as`). The compositor asks for that only while the control is unfolded, the microphone is on and the recording runs, so nothing is measured that nobody sees. Muting turns down one source before the two are mixed
(`Dial` in `vde-filming/src/sound.rs`), over 10 ms so that nothing clicks, and leaves silence, so the picture and the sound never come apart. A muted microphone stays on the folded control. Before a recording `vde-shot` listens with
the level meter of the sound page (`hearing.rs`) as long as the switch of the microphone is on and its bar is shown, and says "No sound" after three silent seconds. Both draw the same wave (`Loudness` in `vde-widgets`).

**Where the card codes no H.264, the processor does** (`vde-coding`, chosen in `filmer.rs` of `vde-render`). The card parts the
picture as before and hands the planes back in memory. The coder writes Constrained Baseline, which everything plays, and is made
for a screen: a block that is as it was costs a comparison, what scrolled is found by the rows and columns that moved and copied
without being coded again, and the rest is shared over threads by slices. It has no filter against blocks, so text stays as sharp
as it was coded and no slice waits for another. The quantiser is that of the card's films, finer for text, coarser for what is busy,
and rises above 3600 bits a block each second. What was coarse is coded again once it stands still. The process then stands
behind the others, a film has 30 pictures a second on fewer than eight threads, and fewer still while coding them takes too long.
No film by the processor is larger than 4096 by 2304, as not every telephone decodes a larger one.

**A screen is shared by a process of its own.** A program asks `vde-portal` for it, `vde-consent` shows the screens and windows
there are, and `vde-cast` films what was chosen until the program lets go. It takes pictures from the compositor as a
helper of the portal, so that turning captures off does not end a share the person agreed to, straight into memory of
the GPU that the other program reads, so none is copied; only a film in YUV is made from a picture taken before. It asks for the next picture once
there is a change to see, no sooner than the other wants one, and a still screen costs nothing. PipeWire hands them over:
`vde-stream` speaks its protocol, and drives the graph so that who looks is woken by the picture and not by a clock. Its records
are shared memory, read and written as a file, which needs no `unsafe`. What is filmed is told to the panel, where a click
ends it and nothing else.

**A region of a screen is a source of its own, and nothing beside it reaches who looks.** `vde_regions_v1`, offered to VDE's own programs alone, makes a source
for `ext-image-copy-capture-v1` of a screen, the size it had when the region was chosen and the part. The compositor draws that part into a buffer no larger than it, so
the rest is never cut off but never there, and a region costs its share of the screen. Nor is the rest told of: the size is that of the region, the pointer is drawn into
the picture and cannot be captured apart, as it would be told where it is, and a region of a screen that got another size or went is over rather than moved. What lies outside the
picture counts for no change (`Areas` of `vde-vk`), and a request in which nothing changed is given back and goes on waiting (`goes_on_waiting`), so neither a
picture nor the damage nor the moment says that something happened beside it. A program that says its whole window is new while only a part of it lies in the region is the
exception: that counts as a change. The canvas of a region is lent to no other session, as it is known by what was drawn last.
`vde-cast` shows the frame of a film around the region (`vde_film_frames_v1`) for as long as it is shared. "Allow without asking again" keeps the screen, its model, its size and
the part, and asks anew once any of them is another. A pointer or a finger from afar is told places in the region and reaches no other, over D-Bus and over `ei`, whose one
area is as large as the region (`Reached` in `remote.rs`). `vde-film` cuts its part out of the picture of the whole screen in the shader that makes the film, so
no copy is saved there by a region, and glass at the edge keeps the blur it has on the screen.

**Control from afar is worked by the compositor and parsed outside it.** A program asks `vde-portal` for it by the
RemoteDesktop portal, and one question of `vde-consent` asks about the screen and the control together. What the program
then says, over D-Bus or `ei`, is read by the portal, which speaks the server side of `ei` itself: `reis` reads a socket
without end and keeps every file and byte it is sent, and nothing outside it can bound that. A thread for each session
hands the compositor plain requests (`vde_remote_v1`), the next batch only once the last was taken, so a flood waits in
the program's own socket. The gates are in one place (`shell/holding_back.rs`): nothing reaches a locked or sleeping
session or a question of the desktop, no key reaches a password field, the person at the computer goes first, and what
is held from afar is let go of when any of that begins. The panel shows it, and a click there or Super+Escape ends it.
Keys from afar are heard by the desktop's shortcuts first, each remote with modifiers of its own, so that a phone or a remote desktop opens the overview
or goes to another desktop (`shell/commanded.rs`, shared with the keyboard here). What ends the remotes, leaves the session, goes to another console, turns a knob or begins a program of the person's own
chords is no shortcut from afar and is typed instead, and a program that takes all keys is given those from afar as well. A switch of windows begun from afar is given up when its remote lets go.
A finger from afar goes the way of one on a screen here: it is a finger to a program that knows them and the pointer to
one that does not, and the seat offers touch while somebody may use it, even where no screen here can be touched. It is
cancelled rather than lifted where the gates close, so that nothing is tapped by that. A letter that no key of the layout
types is written into the text field that has the keys, as an input method writes. Where there is none, as with programs
for X11, the window is lent a layout of one key that types it, and has the person's own again with the next real key.

**The pointer and the keys go to another computer by the InputCapture portal**, for Deskflow and Input Leap, once the
person said yes to the program. The compositor keeps the barriers and decides alone (`shell/elsewhere.rs`,
`vde_elsewhere_v1`). Only what the person's own devices move passes one: never a virtual pointer, control from afar, a
warp or anything the program asks. It passes outward, along an outer side of the screens, while no button is held and no
window carried. From then on no window has the keys or the pointer, what was held is let go of, and the portal tells the
program over the receiving side of `ei` (`sent.rs`, `eis/telling.rs`). Super+Escape, which no program and no setting
takes, brings them back, as do a lock, a console switch, screens at rest, a question of the desktop, a lost input
device, other screens and the end of the program; the same gates keep the barriers shut, as does a password field that
has the keys. What the program was told as held is let go of there before it stops. A program that does not read is cut
off. The panel says that the keys go elsewhere and stays over what fills a screen. A password field that an ordinary
window brings up meanwhile is not noticed, as no window has the keys. With nothing captured each event of input costs
one look at an empty list; a barrier that waits costs a few comparisons, and the way through the portal about 30 µs.

**What is copied goes along only where the person ticked it.** A program asks by the Clipboard portal (`clipboard.rs` of `vde-portal`) before its session begins, and the question about
the control or the input has a switch for it, which is off. What was ticked is kept beside what was allowed for good, and who was never asked is asked. A thread for each session
holds the clipboard as any manager of it does (`ext_data_control_v1`, `SharedClipboard` of `vde-wayland`). The program hears which kinds there are, and the words themselves
go over only as they are pasted, through pipes of the portal's, so that none of them outlives the session: ending it closes them, gives up what was copied from afar and leaves the compositor.
What a password manager marked (`x-kde-passwordManagerHint`) looks like an empty clipboard to the program and cannot be read. Who pastes something from afar waits ten seconds for it at most, 32 may
wait and 16 flow at once, and nothing that was silent for half a minute goes on.

**A camera is read by a thread of its own, and let go of as soon as nobody looks.** `vde-camera` asks the camera portal, which hands it a
PipeWire that shows cameras alone. One connection lists them with their sizes, rates and controls, another takes the pictures of the one in
use, and the session manager links that one to the camera it names. Each picture is developed to BGRA on that thread, mirrored if it is
shown so, and laid where the window takes the newest one; one that was not taken in time is replaced, and the window is told once. A window
that is hidden closes the stream, unless a film is being made. A film is coded from those pictures as one of the screen is (`Filmer::film_pixels`), on
a third thread that is passed by sooner than it holds anything up, and is written by `vde-filming` as films of the screen are.
What the camera can be told (`dials.rs`) becomes the line of values below the picture (`values.rs`), and only what it tells of stands there. A slid value is sent to it with each step and turns its "Auto" off first, as most cameras refuse a value while
they set it themselves. The pictures in the strip of what was taken are read small, one after another, on a thread of their own (`thumbs.rs`): of a film the one the file manager made, and its length from its `mvhd` alone.

**A picture taken of the screen holds the codes that were drawn.** What is written in sRGB, in files and in films, is the signal for
gamma 2.2, so a window that says nothing is captured code for code, and a file made of it says nothing either and is shown as it was.
In PipeWire it is told as sRGB, as there is no viewer that would know it by another name; one that takes it apart and puts it together by
the same curve ends at the same codes. PQ and linear light hold the light itself.

**What is shared keeps its colours and its light** where the compositor offers `vde_film_colours_v1`. A stream is offered in
looks, best first: PQ in BT.2020 with ten bits while the screen shows HDR; linear BT.2020 in half floats where it does or its
corners reach past sRGB, by more than a measurement is out; Display P3 with the sRGB curve in ten bits where its corners reach
past sRGB; a film in YUV for encoders; and `BGRx` in sRGB, always and last. Of a window `BGRA` in sRGB comes right before it. A look is there only where the
session offers its pixels, for the GPU or in shared memory, and within each the settled modifier comes before the open ones and
shared memory last. Every format tells corners, curve, matrix and range. All but NV12 and the two in sRGB flag curve and corners
`MANDATORY`, so that a program that says nothing of colours gets `BGRA` or `BGRx` and never numbers it would misread. What was
agreed on is read back from the format and refused where it is none of what was offered, and the compositor is told to write those
colours before the first picture, again in a session made anew. PipeWire has no field for how bright white and the brightest light
are: they are the node's properties `vde.white-nits` and `vde.brightest-nits`, kept up to date as the light changes.

**A film for an encoder needs no other conversion**: P010 in PQ and BT.2020 while the screen shows HDR, NV12 told as BT.709
otherwise, both of limited range with the colour at the left. NV12 carries the sRGB signal as it is, as `vde-film` does. Matrix
and range are `MANDATORY` in both, curve and corners in P010 too, so who names no matrix never gets one. OBS, GStreamer and
WebRTC name none in what they ask for (as of the end of 2026), so they go on in RGB until they do. PipeWire goes by the list of who looks first, as a
source that drives the graph has the lower say; the order here decides only within one format of theirs that takes several kinds
of pixels. Films stand before `BGRA` and `BGRx` for that case: after them, who takes either would never get one.

It is offered only over dma-buf, where the GPU writes both planes in a modifier and reads what the compositor writes. The
compositor is asked for eight or ten bits in RGB as ever, into one sheet that is never handed over, and the GPU parts it into the
buffer (`Parting` in `vde-vk`, `crates/vde-cast/src/sheets.rs`). The buffer is handed over once the GPU is done, and no picture is
taken meanwhile. A GPU that fails at it goes on in RGB. A buffer has two blocks of data, one for each plane, as OBS, GStreamer and WebRTC read a
file, an offset and a stride for each. Both planes lie in one memory, whose file is sent once for each as the daemon closes them
one by one. No side of a film is odd: the last column or row that is over is left off, never scaled.

**Who looks is waited for.** A picture is handed over only once who looks has finished with the one before, which the record
of its node in the graph says, both where the film drives the graph and where another does. The record of that other one is left
aside, as it only says whether the whole round is over, with whatever else is in it. The picture taken meanwhile waits, no
further one is asked for, and what changes is told with the one after. After a quarter of a second it is handed over all the
same, so that who hangs or leaves stops no film, and who joins beside one that hangs is shown the picture then. With several
looking, the slowest sets the pace of all, as the graph waits for each of them. Nothing wakes the film when who looks is done,
so it looks every three milliseconds while a picture waits.

**A film goes on in the same node** when the light, the size or the card that draws it changes (`crates/vde-cast/src/negotiation.rs`). A change of size is
offered anew whatever was agreed on. Another card is offered anew where it changes the layouts of the look agreed on. Those of a film in YUV stay, and only the sheet the
compositor writes is laid out anew. A change of light is offered anew to one agreed on in P3 or sRGB only when a better look has
come, and never to one in PQ, P010 too, or linear half floats, which hold any light: only the nits and what the compositor writes follow.
A film in YUV is no better look to who has agreed on RGB. The
look agreed on stays in every new list at its place in the order, so that who can take nothing else goes on. PipeWire reaches an
agreement anew for each new list. Until it stands, only a change of size is offered, and the light is looked at again afterwards;
a format PipeWire chose from a list that was replaced meanwhile is refused and chosen again.

**What is see-through in a window stays so.** The compositor writes into a picture of a window how much of each point the window
covers, multiplied into the encoded colours, as PipeWire's users expect. `BGRA` and half floats hand that on. `BGRx` and the ten
bits have no alpha to say it with, so what is clear lies over black there. Of a screen alpha is 1.0.

**What arrives is measured** (`crates/vde-cast/tests/cast`). The real `vde-cast` films a screen and a window of a compositor that
is made up: it speaks the protocols of capture and of film colours and draws patches with `vde-render` in the colours it is told.
A viewer of our own (`stand_ins` of `vde-stream`) names pixels, curve and corners as OBS would, takes each patch apart by nothing
but the agreed format and the nits of the node, and holds it to the light that was drawn within one step of its depth, in every
look: black, sRGB white, mid grey, the corners of BT.709, P3 and BT.2020, 100, 203, 600 and 1000 nits and, in a window, a half
see-through white. A step is one code either side, which is what dithering and the rounding of a half float may cost. It proves
that what is written, what the format says and what the node tells agree from end to end. It does not prove what the compositor
of VDE draws or how it reads a session's colours: that is a program and no library, which `vde-cast` cannot drive without
reaching above itself, so its own drawn tests hold it and the made-up one repeats it. Nor does it prove anything of OBS or a
browser, which read a format their own way. The same made-up compositor, changing
without end, holds how a slow viewer is waited for (`waiting.rs` there), under the film's own driving and under a driver of the
daemon.

**What is filmed into dma-bufs is read by another program** (`cards.rs` there), on a card that shares pictures. The made-up
compositor then offers the card's layouts and draws into what `vde-cast` lends, and a second process of the test takes each
picture from PipeWire, imports it into a device of its own from nothing but the format, modifier, offsets and strides it was told,
copies it out (`takes_back` of `Lender`, which only tests have) and holds it to the same light: ten bits, half floats with light past white,
`BGRA` and half floats of a window with what is see-through, P010 and NV12, in every layout of one plane that the card offers,
`LINEAR` among them. Nothing beside the picture says when it may be read. The compositor answers a capture only once the GPU is
done, and `vde-cast` hands a picture over only after that answer, or after its own parting is done, so the reader waits for
nothing. The test reads one picture that stays, so it is no trial of how that holds under load. It is run again under the
validation layers.

**A film says what changed in it** where who looks asks for `SPA_META_VideoDamage`: up to sixteen areas, clipped to the picture,
past that the one area around them, and an empty one ends the list. They are what changed since the picture handed over before,
from what the compositor says of each capture. Those of a picture that was taken and never handed over, or that who looks had not
finished with when the next one came, are added to the next. The first picture after an agreement, a pause or someone joining is
whole, and so is one shown again (`crates/vde-stream/src/damage.rs`). In a film in YUV the areas are rounded out to even, and reach
one point of colour further right where the last column that changed is odd, as colour at the left is mixed from it too.

**A menu holds the keys no longer than its window does.** A program gets them for a menu only while its window has
them. A click outside, another window or another console closes every menu, whether its program answers or not. That click
goes no further, unless it lands on a panel.
A part of the shell has no keys of its own, and its menus get them all the same. The toolkit gives each menu a
surface of its own, so that none is cut off by the window it belongs to. A submenu is a popup of that popup
(`crates/vde-toolkit/src/face/branching.rs`): a row that leads on sends its message, and the menu the app then offers opens beside it.

**Behind a lock nothing is told.** While the session is locked no picture is given out, not even of the lock itself: what waits for one waits until it is
unlocked, films by VDE's own programs too. Lists of windows and desktops stand still and are brought up to date afterwards, the clipboard is neither read
nor changed, and what a program types or points at goes nowhere.

**A crash never unlocks.** That the session is locked is known to the compositor, which then shows and hears nothing
but the lock, and is kept beside the display's socket for the compositor that comes after it: a file is there while the
session is open and taken away as it locks, so that a full disk, or anything else that goes wrong, leaves it locked. `vde-lock` draws the lock and says
when to open it. While it is gone the screens stay blank, and the one started in its place is asked at once. A session that
nothing could unlock is locked as soon as something can. Lockers of others are heard over `ext-session-lock-v1`, and
where one of them dies `vde-lock` takes over; no other program gets a lock that `vde-lock` let fall. A session that was
begun in a shell on a console and ends while it is locked ends that login too, and the keys of the console reach nothing
while a compositor is on its way. It shows the wallpaper, dimmed, by the same code as `vde-wallpaper`:
`vde-scenery` reads the picture beside the drawing, so that the lock is there before the picture is. Both open per
named screen so each screen can have its own picture, painted wall, or fitting (filled, fitted, centred, or tiled).

**What takes a password reads no picture of others.** The face of a person and the cover of what plays are files that anyone
may have made. `vde_picture::made_small_outside` has them made small by a process that may only reckon, and takes from it exactly
the pixels that were asked for, or none. The login screen reads faces in the same way. Of what plays, the lock tells the title, the
artist and the cover, and can pause it or go to another song; a setting keeps all of it back.

**Pictures are decoded by a process that can do nothing else.** `vde-files`, `vde-view`, `vde-notifications` and `vde-clipboard`, which
take pictures from programs in sandboxes too, hand each file, already open, to a process of their own program that was started anew
(`crates/vde-picture/src/outside.rs`), and so do the wallpaper and what else shows it. `seccomp` leaves it reading what it was given,
writing its answer, memory that cannot be run, and threads; it opens no file, starts no program and reaches no network (`bounds.rs`).
It has a set measure of memory and of processor time, and twenty seconds for each answer. A picture that breaks a decoder or asks for
all memory ends that process and nobody else, and the next picture gets another. One that makes previews lives on for ten seconds
after its last picture, so that a folder of pictures starts one and not hundreds, and the memory that decoding took goes with it.
A notification waits for no picture that lies in a file, which may be on a share that is gone: it is shown, and a few threads
(`fetching.rs` of `vde-notifications`) put its picture in when it comes. One that replaces it and names the same file keeps it
meanwhile.
A program has to call `makes_pictures` first in its `main`; one that does not decodes by itself, as tests do.

**Icons go the same way, but those of the system.** An icon that only root can write and that lies below `/usr` came with a
package of the machine, whose maker can already do all that a broken decoder could, and it is drawn where it is asked for, so
that the first picture of the panel, the launcher and Files waits no longer than before (`is_of_the_system` of `vde-apart`).
What lies anywhere else is drawn by the other process: what a person or a program put below their home, what a tray program or a
notification points to, and what Flatpak exports, which root owns but whoever publishes the program wrote.

**What is read by other decoders has such a process too** (`vde-apart`): the sounds of notifications, what is told of a song or a
film, the words and the first page of a document, and what an archive holds, its listing and what is looked at inside. The program
opens the file and hands it over, with what is wanted of it, to itself started anew, which may read that file, reckon and answer, as
above. It rests for ten seconds and reads the next one. A program names what it reads so in its `main` (`vde_apart::serves`).

**What unpacks, tests, changes or pours an archive reads it in a process that can do nothing else** (`apart.rs` of `vde-packing`,
`pouring.rs` of `vde-apart`). Each such work starts a process of its own, hands it the archive as an open file and shuts it in
as above; the one that an administrator's helper starts runs as `nobody`. It finds the kind, checks the password and decodes, and
tells what lies inside over a pipe, entry by entry. What is more than a little of a file goes through a ring of memory that the
program made and sealed against growing (`ring.rs`), out of which `sendfile` carries it to the file, and reader and writer work at
once: with cores to spare it is no slower than a program that reads by itself, and on one core a few percent. Of a file of a
megabyte and more in a plain tar the reader only says where in the archive it lies, and the program copies it from there
(`plain.rs`), which takes half the work; smaller ones are done sooner by two at once. The program believes none of what it is told: it takes a name only if it stays inside, counts entries, names,
bytes and room itself, lays out the holes of a sparse file only where they add up, makes links by its own rules and takes nothing
that was not asked for. A reader that ends early, says nothing for two minutes or says what cannot be true fails the work with a
message of its own, and what was being made is taken away. To change an archive the reader is also handed the new file, which the
program made, and writes it whole, so kept entries cost nothing on the way; what is added is read by the program and fed to it.
What a drive is filled with is read the same way, and read anew by another reader to compare. What is worked out of a password is wiped once it is used, as far as the crates that read do it themselves, and ends with the
reader at the latest. A program that unpacks calls
`reads_apart` first in its `main`; one that does not reads by itself. The tests of `vde-packing` shut every reader in, so that a
decoder that comes to need more of the system fails them. Making an archive decodes nothing and stays in the program.

**A PDF document is read by a process of its own for as long as it is open** (`vde-paged`, `pouring.rs` of `vde-apart`). It is shut in as above, gets the open file and the password, and
opens, draws and reads pages with `hayro`, which is Rust alone. The window asks for what it needs just now, nearest first: what is in sight roughly, then sharp, then the
words and links there, then the pages beside. Each asking takes the place of the one before, so nothing is drawn that was scrolled past. A page larger than
about 2.6 million pixels comes in pieces of 1024. At most four threads draw, and the one that seeks words lets every page go first. The sizes of all pages
come with the opening, so the length of the document is right from the start, and its contents follow. A page on which the process ends, or which takes more than twenty seconds,
is tried once more by a new one and then shown as one that cannot be; the others stay. The window checks the size of every picture, and that a link leads to a page that
is there, or to the web or an address of mail, before it follows it. Files of more than 1 GiB are refused. The tests of `vde-paged` shut every reader in.

**Dark pages are drawn dark**, not turned round afterwards: each colour keeps its hue and its lightness is mirrored between the dark paper and the ink, and pictures
keep their colours. On white paper a mark is multiplied into the picture of the page (`marking.rs` of `vde-pdf`), so that the letters below it stay black.

**Where a document was left** is kept in `vde/pdf-places` of the state folder, for the last 400 files, readable by the person alone: the page, the spot on it, the zoom and the page count. Cover pictures of the first page (drawn by the same confined process) are kept in a bounded cache under `vde/pdf-covers` of the cache folder, keyed by file path, modification time and size, owner-readable only; nothing of a password-protected document is kept. A file
that is written anew while it is open is read by a second process, and takes the place of the first once it is whole.

**What is looked at comes back without a copy.** The program makes memory by `memfd_create`, forbids it to grow or shrink and hands
it over with the file. The process decodes straight into it (`Pages` of `vde-vk`, the one crate that may map memory), with huge
pages where the kernel gives them, and a thread beside the decoder has the pages of a large picture made ready ahead of it, which
counts where the kernel gives small ones alone. The program then forbids writing to it, which fails while the other side still
could, and only then maps it, so nobody changes or cuts short what is being drawn. What is said of it is checked: the size against the limits, every
length is worked out by the program itself, and that much must have been filled. `vde-view` starts its process as it starts itself,
keeps it for a minute after the last picture, and ends it to call off a picture that was stepped past. It never waits for it where
it draws; only the size of the first picture, which the window opens at, is waited for, a quarter of a second at most. What a camera
wrote, a crop and a turn go the same way: the process reads the file and gives back what is to be written, and the program writes it.
A moving picture has a process of its own for as long as it is shown, which holds it and hands over one frame at a time.

**A document is an archive, and Files reads only the parts it needs.** `vde_work::Document` knows which parts of an OpenDocument, Office or EPUB
file hold its words and which one is the picture of its first page. The search takes the words out of the XML without building a tree, joins those that were
split by a change of letters, and stops at 8 MiB. Films and PDF documents are shown by the pictures other programs keep in `~/.cache/thumbnails`, as long
as they say that they are of the file as it is now.

**A password is checked by `unix_chkpwd`**, the small helper of PAM that may read the passwords, so neither the lock nor
anything it is built of has to, and `vde-dm` asks it in the same way. The session is locked by Super+L, by logind, before the machine sleeps and once the screens
went dark.
Where `vde-lock` could let nobody back in, as the account has run out or is one it does not know, it keeps no lock. It says so in a notification
that stays, and again each time a lock is wanted, which the compositor tells it and locks nothing.

## Logging in

**`vde-dm` is small, and draws and links nothing it could do without.** It has no D-Bus, no PAM and nothing that speaks to a device in it. It reads who may
log in and which desktops are installed (`wayland-sessions`, `xsessions`), has passwords checked by `unix_chkpwd`, and has systemd
begin what it wants begun. Each wrong password makes the next try for that person wait longer, up to 15 s, and nobody else.

**The login screen is a session of its own**: `vde-session --greeter`, as the account `vde-greeter`. Its compositor
begins locked and stays so to its end, as `vde-greeter` never opens it, so no window of any program is ever shown there. `vde-greeter` draws the screen
and asks `vde-dm` over a socket that only its account may open, and which believes only that account. It says a name, a password and
a desktop, and learns no more than whether that was right.

**Super+Alt+S reads the login screen aloud.** The compositor tells `vde-greeter` that it was pressed, and that starts Orca and the sound
of its account, with a folder of its runtime directory to write into, and keeps the choice among its settings. The screen is then read and
worked by keys, and since it is locked, Orca is told none of them.

**One person can be let in without a password as the machine starts**, named in `/etc/vde/autologin`, which `vde-helper` alone writes and only for
the administrator. `vde-dm` obeys it on its first start since the boot: at every start it first writes down the kernel's id of the boot, so
neither a logout, a crash nor a restart of its own begins a second one. An account that has run out, a password that has to be changed, a home of
homed and a file that others could have written leave it to the login screen.

**Who is not in `/etc/passwd` is asked for by `getent`**, which goes through NSS as every program does, so no C library of ours is loaded
and a directory that does not answer is not waited for. People of `systemd-homed` are listed, those of a directory once they have been in, and
where `nsswitch.conf` names a source of its own the login screen also takes a typed name. Their password is checked by `unix_chkpwd` like any
other, so it will do only where that helper gets its hash: homed, and a directory that hands its hashes to root by way of a daemon of its own,
as `vde-dm` may not reach the network. Where NSS shows `*` in place of one, as `sssd` and `winbind` do, nobody is let in and nothing is locked.
A desktop begun by another display manager locks for such a person only if their home is of homed, as nothing has shown that it could let them
back in; `vde-dm` tells the session whose password it checked.
A home of homed is unlocked by `homectl` with the password before its session begins.

**The same `getent` path serves polkit and Settings → People, without ever waiting on a silent directory.** Polkit expands `unix-group` itself and sends
only `unix-user` numbers to `vde-consent` (`consent.rs` of `vde-status`); `vde-consent` ignores any other kind and offers nobody polkit did not name.
The prompt opens at once with whoever is in `/etc/passwd` (and one's own valid `$USER`), or with the first number in words when none is, while a thread
asks `getent` for the remaining numbers all at once within 2 s and merges them in order (oneself first, root last), switching from the initial choice only
before the person has typed or picked. Settings → People opens with `/etc/passwd` and `/etc/group` at once, then fills in `systemd-homed` accounts from
`getent -s systemd passwd` (even if they never logged in) and, where `nsswitch.conf` names another source, a bounded stream of `getent passwd` capped at
100 login accounts within 2 s; system, dynamic and `nobody` accounts are never shown. Administrator membership comes from `/etc/group`, `getent group` for
`wheel` and `sudo`, and `getent initgroups` for non-local accounts not already named there. Accounts outside `/etc/passwd` say where they come from and do
not offer changes that AccountsService can only make to local files. Names and descriptions read from a directory are bounded and carry no control or
direction characters.

**A password that has run out is changed by the system's `passwd`**, which `vde-dm` has systemd run as its person, over pipes, once
`unix_chkpwd` has said that the password is right and has run out. Each thing PAM asks is shown at the login screen in its own words and answered
there, so PAM's rules hold and nothing of ours writes a password. The change lets nobody in: the person signs in with the new one. The password
that had run out was found right a moment before, so `vde-dm` keeps it for ten minutes at most and hands the key made of it over beside that of the new one:
the keyring opens with the old key, is sealed anew with the new one, and asks for nothing.

**Both sessions are units of systemd**, begun by `systemd-run` with `PAMName=`. So systemd opens the PAM session, logind
knows it and it has a console of its own (7). A login screen lets one person in: what it granted is worth nothing once it is gone, and
everything of its account is ended before the next one begins. Console 1 keeps its plain login,
and is shown when the login screen fails five times in a row. `vde-dm` started anew finds a session that is open, and waits for it. An upgrade
of the package therefore kills it (`packaging/vde.install`), and systemd starts the new one under the open session: it and a login screen of another version
need not understand each other, and a stop of its unit would end the sessions.
`pam_systemd` gives a login `CAP_WAKE_ALARM`, and a unit hands that on to all it begins. `bwrap` refuses to run with it, and with it
Steam and Flatpak, so `setpriv` takes it away before the shell of the person begins.

**Console 7 is left blank and without a cursor** between the login screen and a desktop, by `vde-dm` before each handover and by each session
before anything else of it runs. Only letters are written to it and it is put into no other mode, so whatever crashes leaves a console that
shows text as ever.

**A desktop is begun by the login shell of its person**, after `/etc/profile` was read, and with `/usr/bin` on its path whatever the
machine's settings say. No other shell takes its place, so one that holds somebody back does so here too. A desktop of X11 gets its server by `startx`, and is offered only where that is installed. What each
person used last is remembered. A desktop that closes within seconds is told of at the login screen.

### More than one person at a time

**Each session is a unit of its own on a console of its own**: `vde-login.service` on console 7, `vde-login-8.service` and so on up to 12. The login
screen takes the lowest console that none of them has and that logind lists nobody on, and a session that begins from it takes that console over.
`seating.rs` of `vde-dm` keeps who sits where. The login screen comes back when the session in front ends or nobody is left; one that ends behind
another changes nothing on the screen. Started anew, `vde-dm` finds the units that are open and waits for them. Nobody gets a second desktop: who is
signed in, or has a graphical session from elsewhere on a console, is brought to it.

**"Switch person" locks, and only then switches.** The start menu and the search ask the compositor (`lock_for_another` of `vde-shell-v1`), which
locks and tells the locker; the lock screen has the button itself. `vde-lock` asks `vde-dm` for the login screen only once the compositor has said
that every screen shows the lock, the very word the machine waits for before it sleeps. Where no such word comes, as without a locker, with one that
could let nobody back in, under another program's lock or not within 5 s, nothing is switched. While it asks, neither a password nor a finger opens
the lock.

**A session left by Ctrl+Alt+F1 to F12 locks itself where the person wants it** (`locks-when-left` of `[rest]`, off as VDE comes). What counts is that
logind takes the graphics card away, so leaving it by `chvt` or `loginctl` is the same. The lock holds before anything can be drawn again.

**The login screen looks like the desktop of who logged in last**, and then like that of whoever is chosen there. Root reads nothing for that:
`vde-dm` makes each person a folder in `/var/lib/vde-looks` that they write and the login screen reads, and `vde-wallpaper`, as that person, puts
its colours and a copy of the wallpaper (64 MB at most) there. The login screen takes only plain files of that very folder and follows no link.

**Who may ask `vde-dm` is very little.** `/run/vde-dm/session` can be connected to by everybody, and is heard only where the kernel says that who
connected is a direct child of the `vde-session` of a session `vde-dm` began itself, and runs as its person. It has three things to say: whether
another person can sign in, that it wants the login screen, and that it waits to be opened. The login screen is given to the session in front alone,
at most once in 2 s. The messages are the bounded ones of `vde-greet`, and at most 16 are heard at once.

**Other desktops and tools ask over `org.freedesktop.DisplayManager`**, as they ask LightDM and SDDM: `SwitchToGreeter`, `SwitchToUser`, `Lock`, who is signed in
and on which seat. It is not `vde-dm` that owns the name, as that would put D-Bus into the one process that is root. `vde-seats` does, as an account of its own
that may open nothing but `/run/vde-dm/seats`, and it says there what was asked and the number of who asked, as the bus knows it.

- **Nobody is obeyed but who sits in front**, and root. Anybody else, signed in behind or not at all, hears that it is not theirs to ask, and nothing moves.
- **A session is never left open.** LightDM leaves that to who calls. Here `vde-dm` has logind lock the session first and waits at most 5 s until the session says
  that it is locked. Otherwise, as with a desktop that has no lock, nothing is switched. Once in 2 s is the most.
- `SwitchToUser` shows the login screen and lets nobody in, whoever is named. There is no guest. A session has `XDG_SEAT_PATH` and `XDG_SESSION_PATH`, by which
  `dm-tool` and other desktops find this.
- Who took `vde-seats` over could lock the session in front and show the login screen, and could say so of whom they like. They learn who is signed in, which
  logind tells everybody, and can let nobody in.

**A right password at the login screen opens that person's lock, so it is asked once.** `vde-lock` holds a connection to `vde-dm` while the session is
locked. `vde-dm` writes "open" to it after `unix_chkpwd` said the password of this very account is right, only to the session of that account, and only
once its console is in front. The lock believes only a peer that runs as root, at a socket in a folder that only root writes to, and as it cannot be
looked into, no program of the person can take the line from it. The keyring gets its key as it does at a login. logind's `Unlock` is not heeded:
logind lets the person's own programs call `UnlockSession`, so to heed it would let any of them open the lock. Where the line is not there, as
after the lock or `vde-dm` was started again and gave up reconnecting, the session shows its lock and asks once more.

**Who turned it on signs in with a security key or a finger.** It is off for everybody at first. Settings turns it on for the one who asks, by `vde-helper`, for their own
password, and it is kept in `/etc/vde/without-a-password/<number>`, which only root writes and which names the person too. It is for those alone who could be let in
without a password at all: not for a home of homed, which needs it, nor for an account that has run out or whose password has to be changed.

- **Only a key that asks who holds it signs in**: one that was added with its PIN, or that reads fingers itself. A key that is content with a touch opens the lock and
  no more, as the small ones stay in the computer for years. What counts is how it was when it was added, and not what it says now: who finds
  such a key could give it a PIN of their own. One that got a PIN later is added again, and takes the place of its former self.
- **Root speaks to no key.** The account of the login screen does, which logind gives the keys as it does to who sits there. `vde-dm` draws 32 bytes by
  chance, and looks with `vde-proof` at what comes back: signed by a key of that person, for VDE, touched, with the PIN or a finger, over this challenge, for signing in
  and for this name. A challenge is good once, for 120 s, at the connection that asked for it, and only while the login screen is in front.
  Keys that are plugged in together are asked with the same one, the one before it still counts for a key that was asked earlier, and the first answer ends them all. What was signed for the
  lock or for polkit is worth nothing here, nor what was signed for somebody else.
- **How far a key counted is kept by root**, in `/var/lib/vde-dm/security-key-counts`, where no program of the person sets it back.
- **A finger is read by `vde-seats fingers <name>`**, which `vde-dm` begins for just that and which writes one letter for each thing the reader says. `fprintd` is believed
  as the lock believes it. A finger that matched counts for 30 s and once. Five wrong ones end it for that person until their password was given, however
  often the login screen comes and goes.
- **Neither gives a password**, so the keyring asks for it once, when it is first needed. They open the lock of a session that is open already, as the password does.
- **The password is asked for first on the screen** and works all the time. Nobody is told who has a key before they are chosen; who may use one is in the list
  that only the login screen hears.

**What is typed elsewhere reaches no session behind.** logind takes the input devices from a session that is not in front and revokes what it had
opened, the compositor lets every key go, and new descriptors are handed over when it comes back. A lock that is behind lets go of the reader of
fingers, so that it is free for who sits there and no finger opens a session that nobody looks at. It asks logind whether it is in front rather
than believing what a signal says.

**The login screen says who is signed in** and nothing of what they run, and offers them no choice of desktop. While others are signed in logind
wants an administrator for turning off and restarting. Nobody can answer that at the login screen, so it offers only what needs no answer and says why;
where the administrator's rules need none, it says that somebody is signed in and asks first. In a session the question before it says so, and then
`vde-consent` asks for the password as polkit has it.

**There is always a way in.** A login screen that fails five times while somebody is signed in gives way to the session that locked itself to ask for
it, or else to the text console, and is tried again when asked; no session is ended for it. With nobody signed in, console 1 is shown as before. A
console that does not come within 2 s leaves who asked where they were.

Ctrl+Alt+F1 to F12 go from console to console as ever and lock nothing *(open)*: a session left that way is open to whoever switches back.

## Crates

```
vde-compositor        bin
  ├── vde-render          a scene, turned into what the GPU draws
  │     ├── vde-vk            Vulkan behind a safe API; the one crate with `unsafe`, so memory is mapped there too
  │     ├── vde-coding        films coded as H.264 by the processor, where the GPU codes none
  │     └── vde-text          fonts found, text laid out, and letters shaped
  ├── vde-color           primaries, transfer curves, the conversion to a display
  ├── vde-dates           when it is light and when the night light is warm, by the clock or the sun
  ├── vde-edid            what a display says of itself
  ├── vde-pace            when a frame starts and when it is shown
  ├── vde-wm              windows and menus, their order and their places; no Wayland, no GPU
  ├── vde-kin             who began a process: the session, a program of ours, or another
  ├── vde-kms             cards, connectors, modes, and what is shown on them
  │     └── vde-color         (above)
  ├── vde-nested          windows of another desktop in place of screens, for trying VDE; never in a usual build
  ├── vde-input           input devices
  ├── vde-seat            the session's right to the devices, from logind, and to go before others, from RealtimeKit
  └── vde-protocol        VDE's own Wayland protocols, both ends, and one that no library has code for yet
vde-session           bin
  └── vde-supervisor      keeps processes running
vde-x11               bin: the window manager of programs that speak X11
  └── vde-protocol
vde-lock, vde-settings  bins
  └── vde-status
        ├── vde-buds          what AirPods and headphones like them say and are told, as packets; no socket
        ├── vde-fido          security keys spoken with, and cared for
        │     ├── vde-proof         what is given them to sign, and what they signed checked; no device and no parser of one
        │     └── vde-password      which of them belong to whom, as only root writes it
        └── vde-password      (below)
vde-hands             bin: the on-screen keyboard, and the bar that says what the next click is
  └── vde-keys            a keyboard as keys, what is held on it and how it is drawn, for vde-lock and vde-greeter too
vde-dm, vde-greeter   bins
  ├── vde-greet           what they, and a session, `vde-seats` and `vde-dm`, say to each other, and the order it goes in
  ├── vde-proof           (above), for `vde-helper` and `vde-consent` too
  └── vde-password        a password checked by PAM's helper, how long a guess must wait, who may log in
vde-secrets           bin: the keyring, for programs and for VDE's own
  └── vde-vault           the sealed file, who may read what, and the words spoken at its door
vde-askpass           bin: what ssh, git and sudo ask, put to the person or answered from the keyring
  └── vde-secrets-client      a keyring asked over org.freedesktop.secrets, for vde-shares and vde-consent too
vde-afar              bin: a folder of another computer, served over SFTP
  ├── vde-sftp                SFTP version 3 and the system's ssh, shared with vde-fetching
  └── vde-shares              addresses, computers found on the network, and what is mounted
vde-wallets                 lib: reads what KDE and GNOME keep, for vde-keyring
the shell and applications    bins
  └── vde-toolkit         elements, layout, the loop of an application
        ├── vde-render
        ├── vde-widgets       tabs, menus, settings and the rest, as shapes; no Wayland, no GPU
        ├── vde-wayland       a client's window, input, clipboard and input methods
        ├── vde-config        the settings file, the administrator's rules and the table of protocols
        ├── vde-theme         colours, light and dark
        └── vde-aloud         a tree of what a window shows, told to screen readers over AT-SPI2
vde-fetch             bin: downloads, over vde-fetching
vde-pdf               bin: PDF documents read in tabs
  └── vde-paged           a PDF document read and drawn by a process that can do nothing else; no window
        └── vde-apart           (below)
vde-terminal          bin: shells in tabs, each in a grid of letters
  ├── vde-pty             a pseudo-terminal, the program in it, and the scripts by which a shell marks its prompts
  ├── vde-vt              what a terminal is told, and the lines and the screen that come of it; no drawing
  │     └── vde-vt-pictures     pictures sent to a terminal, put together and decoded
  └── vde-work            (below), for the dialog that asks which files to send
vde-document          a text being edited: rope, selection, undo, search and wrapped rows; no drawing
vde-syntax            what in a program or a file of data is what, line by line, in 40 languages; no drawing
vde-packing           ZIP, 7z and tar with their ways of squeezing, listed, unpacked and made; no drawing
  └── vde-apart           (below)
vde-compress          how to compress, asked in the dialog of vde-files and in a tab of vde-archive
  ├── vde-toolkit         (above)
  └── vde-work            what is done with files, and how far it is; no drawing
vde-bpf               pure-Rust BPF ELF assembler and cgroup socket/DNS steering loader over aya; shared by vde-traffic and vde-helper
vde-load              what runs and what it uses, from /proc and /sys, as programs
  └── vde-traffic         what each socket of a person sends and receives, counted in the kernel; only vde-helper uses it
vde-drives            drives and their parts through UDisks: made, resized, locked, written to and measured
vde-status            sound and how it is played, network, Bluetooth, battery and missed notifications, as they change
vde-search            what the start menu and the search find beside programs: sums, settings, files, commands, ways to leave
vde-holds             containers, images, volumes and networks of Podman and Docker, seen and steered over their sockets; no window
vde-faces             installed fonts understood, cached, inspected apart, installed, disabled via fontconfig and removed; no window
vde-fonts             the window over vde-faces: every installed font in one's own words, compared, axes and features tried live, letters found and copied, installed, turned off and removed
vde-printing          printers, their jobs and their usual choices, seen and steered through CUPS over its socket; no window
vde-mice              Logitech HID++ 2.0+ and table-driven Razer, SteelSeries, Sinowealth/Glorious and Roccat mouse DPI, report rate, battery and onboard profile mode over hidraw; no window
vde-pads              gamepads found, grouped with their motion sensors, touchpads and batteries, read live, rumbled and calibrated; no window
  └── vde-config          (above)
vde-sums              a sum as a person types it, with units, reckoned exactly where it can be; no drawing
vde-sqlite            SQLite databases of other programs read, never written: a table whole, or a row and what an index has of a text;
                      for the cookies of Firefox in vde-fetch and the packages of RPM in vde-files
vde-seeing            how far a coded film looks from its original, by XPSNR and VMAF; no window, no decoding
vde-asking            requests to a service that a TOML file describes, and what is found in the answers; no window
  └── vde-fetching        (below)
vde-services          the folder, the keys and the settings page of services that a file describes, for every app that has them
  └── vde-asking          (above)
vde-fetching          downloads over HTTP, FTP, FTPS, SFTP and BitTorrent: queued, split over connections and mirrors, gone on with after a crash; no window
  └── vde-sftp                (above)
vde-sky               places found, Open-Meteo forecasts, air quality and pollen fetched and cached, moon reckoned, and a day told in a sentence; no window
  ├── vde-fetching        (above)
  └── vde-words           (below)
vde-weather           bin: the forecast for the places a person keeps
  └── vde-sky             (above)
vde-keeping           deduplicated, compressed and encrypted backups, checked, thinned out and restored; no window
  ├── vde-core            (below)
  └── vde-packing         zstd compression in pure Rust
vde-words             the language that is spoken, its numbers and plurals, and the words crates share
  └── vde-words-build     Fluent catalogues turned into functions while a crate is built
vde-dates             days and times in the words of the person's language, and when a night is warm
vde-start             how the start menu is laid out and what its items are called, for the panel and for its page in the settings; draws nothing
vde-taskbar           what the items of the taskbar are called and show, for the panel and for its page in the settings; draws nothing
  ├── vde-dates           (above)
  └── vde-toolkit         (above)
vde-programs          desktop entries, icon themes, starting programs
  └── vde-picture         PNG, JPEG, GIF, WebP and SVG read, played and scaled
      ├── vde-color           the curves and primaries their colours are brought into sRGB by
      └── vde-apart           a process that may only read what it is handed, for decoders
vde-stream            PipeWire's own protocol: pictures handed to other programs and taken from cameras, and the sound graph heard and tuned
vde-eye               cameras asked of the portal, listed live over PipeWire and developed to BGRA on a thread of their own
  ├── vde-picture         (above)
  └── vde-stream          (above)
vde-filming           a film written as it is made, for vde-film and vde-camera: what is heard coded in Opus beside the pictures
  └── vde-reel              MP4 written in parts, so that a film cut off still plays
vde-tether            the sealed line between a phone and this computer: paired by a code, found again after every break; no window, no D-Bus
vde-core              geometry, scale, colour, shared memory, secrets, how a program ends
  └── vde-color           the colours a picture says it is written in
xtask                 the checks
```

`ALLOWED` in `crates/xtask/tests/layering.rs` is this graph as a table, and its tests hold it:

- no process is built into another;
- the session and the display manager reach neither the GPU, nor Wayland, nor the toolkit;
- the compositor never reaches the toolkit.

An edge the table allows need not be declared until code uses it.

## The search

The start menu and the search over the whole screen ask the same `Search` in `vde-search`, and only show what it finds.

- **Settings are never written down twice.** `vde-settings --list` builds its pages without a window and tells the name, the
  group and the words of every row, which takes a few milliseconds. The search asks once for each language that is spoken. A row
  that was found is opened by `--page` and `--setting`: the page is scrolled to it and it is marked.
- **A command** is offered where its first word is a program that can be run, always last. It is handed to a shell as it was
  typed. In a terminal, a shell stays open after it.
- **What ends something asks first**, a sum is only reckoned up to 200 letters, and files are looked for on a thread of their own
  that stops when another letter is typed.

## Backups

`vde-keeping` is the backup engine, without a window or D-Bus. What it writes, and why nothing needed is ever deleted, stands in
[`BACKUP-FORMAT.md`](BACKUP-FORMAT.md); a store of version 1 is kept in `crates/vde-keeping/tests/fixtures/v1_store`, and a test opens, checks and restores it.

- **Pieces and packs.** Files are cut by what they hold (FastCDC, 512 KiB mostly) at places that depend on the main key, and named by a BLAKE3 keyed with it. Small files share frames of 256 KiB, which are squeezed by `vde-packing` and sealed
  by XChaCha20-Poly1305 together. That is what makes many small files small: one by one they squeeze badly, and each would need a seal of its own. Frames go into packs of 64 KiB to 16 MiB, filled up by 6 % at most, so a run that changed
  little adds little. What a small file costs is that up to 384 KiB are read to get it back.
- **Keys.** A random main key, sealed by each password (Argon2id, 256 MiB and 4 passes) and by a recovery key that is written on paper. A new password changes one object. It doesn't lock out who had the old one and a copy of the store.
- **Nothing is written over.** `Store` puts, reads, lists and deletes, and `put` refuses a name that is taken. `LocalStore` syncs a file, names it, syncs it again and syncs its folder; the second sync is for FAT, which loses the length of a
  file otherwise. `MemoryStore` is for tests.
- **Claims and retirements instead of a lock.** A run says that it goes on, and thinning marks packs a day before it deletes them. A claim that was not renewed for three days counts as dead; a run that outlives its claim finds out before it
  says that it is done. Four computers with wrong clocks play against each other in `tests/beside.rs`.
- **What did not change is not opened.** A file counts as unchanged when inode, size, `mtime` and `ctime` are the same, its pieces are still there, and it had not changed within moments of being read. `atime` is kept but makes no run
  write anything. Other file systems below are left out and told of, unless asked for.
- **btrfs** freezes the folder for the run, and the frozen copy goes when the run ends, or at the next run if it was killed. A person can only delete such a copy where the drive is mounted with `user_subvol_rm_allowed`; elsewhere no
  copy is made, and files that change while they are read are tried again and then marked.
- **One bad thing costs one thing.** A file that can't be read, a spoilt index, key slot, backup or piece is told of and the rest goes on. Packs speak for themselves, so a lost index costs time only. A piece that is gone is carried over again by the
  next run that meets it, which heals older backups too, and `repair` looks for it in the files on the computer.
- **Thinning keeps what it is not told to drop.** `plan_retention` is counted for each computer and folder apart, a policy that says nothing drops nothing, and every decision says why.
- **Getting back** never follows a link and never leaves the folder (every folder is opened with `O_NOFOLLOW` from the one above it, by a name that holds no `/`). Each file is written beside its place and named when it is whole, so a file that is there is replaced whole or not
  at all. What lets a program act as another person (setuid, setgid, file capabilities) and devices come back only when asked for. `RestoreReport` names what failed and what is lacking on what came back.
- **Settled limits.** Folders nested deeper than 500 and a folder whose listing is longer than 512 MiB (some millions of files) are told of and left out. On FAT, which has no `ctime`, a change whose `mtime` was set back is not found. So isn't what a program writes through a mapping of a
  file before the kernel has written it back.
- **How it was tried.** `tests/cut_off.rs` stops each step of the disk in turn, in first and later runs, thinning and a change of password, and loses what was not synced. `src/strangers.rs` seals lies with the right key.
  `cargo xtask drives-test` runs it on btrfs and ext4. Beside that, a virtual machine was switched off in the middle of runs 14 times on each of ext4, btrfs, FAT, exFAT and NTFS: none of about 370 backups reported as done was lost.
- **In memory** it needs about 50 bytes for each piece in the store and 35 in its indexes: 50 MB and 36 MB for a million pieces, which are a million small files or 500 GB of large ones. Each run loads all indexes.

Measured in release, in memory (`/tmp`), beside `borg` 1.4.5 (`repokey-blake2`, `-C zstd,3`). About 0.28 s of each time and the 265 MB of memory are what the password costs; `borg` takes about 93 MB. Not measured beside `restic`, which was not at hand.

| | `vde-keeping` | stored | `borg` | stored |
|---|---|---|---|---|
| 20,000 small files (78 MB), first run | 0.93 s | 12.78 MB | 1.44 s | 19.74 MB |
| nothing changed | 0.35 s | +0 | 0.69 s | |
| one file changed | 0.39 s | 12.85 MB | 0.70 s | 19.78 MB |
| everything read and checked | 0.50 s | | 0.87 s | |
| restored | 0.67 s | | 1.08 s | |
| 8 large files (268 MB), first run | 0.48 s | 180.37 MB | 0.89 s | 178.31 MB |
| nothing changed | 0.30 s | +0 | 0.20 s | |
| a few bytes changed in the middle of one | 0.36 s | 180.69 MB | 0.32 s | 183.62 MB |
| everything read and checked | 0.39 s | | 0.69 s | |
| restored | 0.55 s | | 0.70 s | |

400,000 tiny files take 2.2 s at first, 1.4 s when nothing changed, and 4.6 s to restore.

## Downloads

`vde-fetching` loads what it is handed and knows no window. A `Fetcher` takes orders and gives snapshots, each at once and without waiting: one thread keeps
the list, and a few more load. `vde-fetch` is its window.

- **A file is split while it loads.** The first answer tells its length, and as many connections as the server may be asked for begin at even parts. One that is
  done takes from the connection that needs longest, in the measure of how fast both are, so that all end together. What stands still loses all it had left.
- **A file has its own name only once it is whole.** Until then it is `name.part`, with a journal beside it. The journal is written only after the bytes it
  names were brought to the disk, each note with a checksum, so after a power cut it never tells of more than there is. A download goes on only where `ETag`,
  `Last-Modified` and length are those of before; where the server gives none, the last bytes are loaded again and compared. A file of less than 1 MiB has no
  journal. It is brought to the disk with others some seconds after its end, and loaded again if the computer went down before.
- **Nothing a server says is believed.** A name is cut to its last step and to letters one can see. A part that is not the one asked for ends the use of parts.
  Sign-ins and cookies go to the server they were given for and to no other one after a redirect, and nobody is led from HTTPS to HTTP without being asked.
  Sign-ins are never written down.
- **HTTP/1.1, FTP, FTPS and SOCKS are its own**, and so are magnet links, peers, trackers and the DHT. `protocol.rs` sits between `haul.rs` and the protocols so the engine above asks only for size, ranges and streams. `examples/measure.rs` measures it against `aria2c` over loopback.
- **FTP and FTPS** run in `ftp/` as a sans-IO reply parser and state machine over a thin async driver, reusing `rustls` and `Truster` without a switch to skip certificates. `ftp://` upgrades via `AUTH TLS`, `PBSZ 0` and `PROT P` whenever `FEAT` offers TLS, and fails rather than falling back to plain text. Named credentials are refused over plain text unless explicitly allowed for that download (`allow_without_encryption`); anonymous may be plain. `EPSV` is tried before `PASV`, the host inside a `PASV` reply is ignored in favour of the control host, ports below 1024 are refused, replies are bounded in length and line count, CR/LF/NUL in paths or names are refused before anything is sent, and folders are refused with `IsAFolder`.
- **SFTP** runs in `sftp.rs` over `vde-sftp` (lifted out of `vde-afar`) and the system's `ssh`, so keys, agents, known hosts, `~/.ssh/config` and `vde-askpass` work as in `vde-afar`. Hosts and users beginning with `-` are refused, nothing from a link becomes an option of `ssh`, unknown or changed host keys are never accepted silently, folders are refused with `IsAFolder`, and up to 32 pipelined reads stay in flight per stream. An HTTP proxy never carries FTP or SFTP and is never bypassed silently (`ProxyNotSupported`).
- **A Metalink's pieces are checked one by one before the whole checksum.** Both RFC 5854 and Metalink 3 forms are read, taking the strongest known algorithm
  and leaving out spoilt lists or those above `MOST_PIECES`. Wrong pieces are taken out of the journal and loaded again alone, from another mirror where there
  is one; the same piece wrong three times ends the download.
- **A torrent's pieces are checked before they count**, and a peer that gave a wrong one alone is not asked again. Peers are met encrypted first and openly if
  they know no encryption. Trackers of a private torrent are the only ones asked about it.
- **Torrents of version 2 and of both versions (BEP 52)** go through the same board, files and swarm as the older ones. `file_tree.rs` reads the files, and
  where a file does not fill its last piece, `Metainfo` lays padding behind it, so that a place in the torrent means the same in every version. Padding is never
  asked for, written or counted in what a person sees. `merkle.rs` holds the trees of SHA-256 over blocks of 16 KiB, and `Sums` alone says whether a piece is
  right: by SHA-1, by its tree, or by both where the torrent has both.
  - *Two names.* `Identity` holds the SHA-1 name, the SHA-256 name or both. The second is cut to 20 bytes for handshakes, trackers and the DHT. A torrent of
    both versions is looked for and met under either, and whoever is greeted by the older one and sets the bit for version 2 is answered by the newer one. The
    journal and the list go by the older one where there is one, so that what was begun before version 2 was known goes on.
  - *Layers.* The sums of the pieces lie outside the part that is hashed, so a magnet does not bring them. They are asked from peers in runs of 512, each with its
    proof, and nothing is taken that does not lead to the root in the torrent. Who lies there is left. A piece that cannot be proven yet is not asked for, unless
    the torrent has SHA-1 sums as well: then it loads by those, and the whole file must lead to its root in the end, or the download fails with
    `TorrentHalvesDiffer`. What was learned is kept in the list with the torrent.
  - *Asks of others* are answered up to 8192 sums at a time and 64 asks waiting, from the layers or, for blocks, from pieces that are had. What needs the disk
    is told only to those who may load.
  - *What is refused.* Halves that describe different files, sums that do not lead to their root, one root for two sizes, trees deeper than 32 folders, more than
    a million files, and a tree that is not written in the one way bencode allows. Names follow `safe_name`, and those that fall together are kept apart. In
    the list of downloads a torrent whose halves differ is read by its first half alone, as it was before.
  - *The list of downloads* is marked `fetched6`. `tests/lists` holds a `fetched3` and a journal written by the code before it, `tests/torrents` the torrents
    libtorrent tests itself with. Earlier `fetched1` through `fetched5` lists continue to load unchanged.
  - *Wrong blocks and `so=`.* Where a version 2 or hybrid piece fails its check and has more than one block, `Swarm` asks a peer that speaks version 2 and holds
    the piece for its leaf block sums (`base = 0`, `proofs = 0`), verifies them against the piece sum, and resets only the blocks that differ on disk; only the
    peer that sent a wrong block is blamed. So that the right one is, `one_lands_at_a_time` is held from asking whether a block is still needed until its
    giver is written down: two peers may send the same block at once. Without the leaves (or when no peer answers), the whole piece is loaded again as before. `so=` in a magnet (BEP 53)
    is read strictly as comma-separated indices or inclusive ranges (at most 1024 entries), kept until metadata arrives, and mapped over non-padding files;
    indices beyond the torrent are left out, an unreadable or empty selection falls back to all files, and any later choice by the person wins.
  - *What is left.* Others get the layer of a file only once all of it is known. Links in a tree become empty files.
- **Peers over uTP (BEP 29)** run in `torrent/utp/` in pure safe Rust with no C libraries and no torrent knowledge: `packet.rs` reads and writes the 20-byte
  header and extension chains (bounded to 2048 bytes, 8 extensions and 64-byte SACK bitmasks), `state.rs` is a clockless sans-IO connection state machine
  (1200-byte payload to stay under the 1280-byte IPv6 minimum MTU, 256 KiB send and receive windows, 256-packet reorder cap, 16-bit sequence wrap-around,
  selective acknowledgement, fast retransmit, exponential backoff, zero-window probing and LEDBAT with a 100 ms delay target), and `driver.rs` multiplexes
  connections over the UDP socket of each address family. That socket is shared with the DHT, as others expect to find both on one port: `datagrams.rs`
  opens it (on the TCP listener's port when free), is the only one to read it, and hands what begins with `d` to the DHT and the rest to uTP. Outgoing dials race TCP and uTP so the first
  handshake to stand is kept and the peer never counts twice. MSE/PE encryption, speed limits, private torrents and `share_with_strangers` apply equally; when
  `share_with_strangers` is false or any HTTP/SOCKS proxy is configured, uTP neither
  asks nor answers. A lost packet is sent again, and the window halved, at most once a round trip. A dial given up leaves nothing behind, and a closed
  connection is forgotten after 30 seconds whatever the other side says. Half-open connections are capped at 64 (4 per IP) and total
  connections at 256, resets are honoured only from the matching address and connection id, and no stranger receives more bytes than it sent before the handshake
  completes.
- **Web seeds (`url-list` and `ws=`)** load whole pieces over the crate's own HTTP in byte ranges across file borders, through the same board and the same check as
  peers, taking unbegun pieces until the end. A piece is summed in memory before
  it is written, so that a lying seed never writes over what a peer gave. Only `http` and `https` addresses are kept, up to `MOST_WEB_SEEDS`, following the crate's redirect rules (no
  downgrade from HTTPS, no other scheme, at most twenty hops, and local addresses handled the same way as any other HTTP download in the crate). A seed that
  answers without ranges, with another size, 404 or a wrong piece is left aside for good; line trouble, 429 or 503 pauses it, honouring `Retry-After`, and it
  never fails the torrent. What it loads counts under the download and global throttles, and as loaded but not as shared.
- **Local service discovery (BEP 14)** announces non-private torrents over `239.192.152.143:6771` and, where a local interface carries IPv6,
  `[ff15::efc0:988f]:6771`, with address reuse so several engines may listen on one computer and a random cookie so each passes over its own words. Announcements
  go out only on non-loopback multicast interfaces when a torrent begins and then at most every five minutes, never more than once a minute, and stay off for
  private torrents or when `share_with_strangers` or `find_local_peers` is false. Heard packets are bounded in length, checked for form, non-zero port and a
  loaded info hash, rate-limited by the minute, and taken only at the sender's own address, which over IPv4 must be a private one.
- **The DHT speaks both IPv4 and IPv6 (BEP 32)** through separate routing tables, peer stores and UDP sockets (shared with uTP, the IPv6 one `IPV6_V6ONLY`, sharing the IPv4
  port when free), and the incoming peer listener answers on both families on that same port. Meeting points are resolved for both families; lookups and
  announcements run in both at once, honouring `want` (`n4`, `n6`, both or default by sender family) with 38-byte `nodes6` entries and 18-byte `values` over
  IPv6. Replies carry the requester's packed address in `ip` (BEP 42), read-only senders (`ro: 1`, BEP 43) are kept out of the tables, tokens rotate and are
  bound to the sender's address, unusable addresses (mapped IPv4, link-local, multicast, unspecified, port 0) are dropped, and table slots, peer-store slots and
  query rate limits are capped per IPv4 host and per IPv6 `/64`. When IPv6 is unavailable or unreachable, IPv4 carries on silently without failing or logging;
  because `[::]` binds on Linux even before a global address is configured, IPv6 that arrives later is used on the next lookup without a restart. Private
  torrents never touch the DHT.

### Asking a service that a file describes

`vde-asking` sends requests that are written down in TOML and looks for values in the answers. It knows no window and no service by name, and uses the HTTP and TLS of `vde-fetching`
(`Requests::call`: one request with a body, one answer, no redirect followed).

- **A file is checked whole before anything is sent.** A name that nobody gives, a path or condition that cannot be read and a body that does not fit its method are a `Flaw` with its place
  in the text, so the line can be shown. Each value is encoded for where it stands: path, query, form, JSON, header or part of a form.
- **The server is written out.** Nothing may be filled in before the end of its name, it needs HTTPS unless it lies on this computer or in the network around it, and the address that
  comes out is compared with it once more. So the servers that may get a key are known from the file alone.
- **A redirect takes nothing along to another server**: neither headers nor body. It is refused if its address holds a key, leads from outside into the local network or gives up encryption, and after five of them.
- **An answer has at most 4 MB** and its time, a pattern at most 1 MB once it is built, and what the service says is one line of 300 letters, from which the keys are taken out. `Debug` of a value never tells it.

`vde-services` is what apps share that keep such files: `Shelf` (a folder of `<id>.toml`, written for the person alone, `.toml.off` while one is turned off), `Keys` and the list and page in the settings.

- **A key lies only in the keyring, under the servers the file names.** A file that is changed to name others finds no key and has to be given one anew, even while the old one is shown. Without a
  keyring a key is known until the app closes, and the page says so.
- **What is imported is shown first** and kept once Save is pressed.

### Downloads that a provider fetches

A provider file of `vde-fetch` (`~/.config/vde/downloads/providers`) has **ways**, each with what it takes (magnet links, torrent files, links of certain servers), the requests `send`, `choose`, `look`, `link` and `remove`, where the files
are listed, and the conditions for ready and failed. A way without `look` gets its link at once. No provider is known to the program by name.

- **`Errands` keeps what is still there** in `with-providers.json` beside the engine's list, and its one thread sleeps until something is due: it asks as often as the file says, more rarely the
  longer it takes, and not at all while paused, failed or done. After a restart it asks on, and what was sent is never sent twice by itself.
- **What is ready becomes downloads of the engine**, several files in a folder of their name. The name of a file never leads out of that folder.
- **A real link is a secret**: it may hold a token, so the row, "Copy link", the history and programs that ask over RPC get what the person gave, and the query is cut off once a download is finished. A link
  that holds the API key itself is refused, and so is one into the local network unless the provider lies there.
- **A link that is over is asked for again** (`Fetcher::lead_to`) as soon as the server refuses it, and after half an hour before a paused download goes on. What is there stays, if the file is still the same.
- Rows with a provider have numbers from `Download::FIRST_WITH_A_PROVIDER` on and come last. Programs that use the RPC of aria2 see them once they are downloads.

### Uploading screenshots

An uploader (`~/.config/vde/uploaders`, `Uploader` in `vde-asking`) is one request that sends `{picture}` as part of a form or alone, or `{picture_base64}` inside a form or JSON, and says where the link, the thumbnail and the deletion link are in the answer.
A link may be built from several values (`build`, `from`). It is off until turned on in the settings, and nothing of it is shown before.

- **`vde-shot upload <picture>` is a process of its own**, begun by the tool, the editor and the notification once the picture is a file, so nothing is lost if the upload fails and no window waits for the network. It speaks
  through one notification: the share, then the link or the reason with Retry.
- **Pressing Upload is the whole answer**: nothing asks again, whichever server the file names. Upload may also be what Enter does (`afterwards = "upload"`), and then a picture of a screen or window taken by its key is uploaded at once.
  While uploading is off or has no uploader, that is "Save and copy" (`Pictures::with_uploads`).
- **A file of ShareX is brought over whole or not at all** (`sharex::brought`), with `{…}` or, up to version 13.7.1, `$…$`. A function we do not have is named. Keys in headers, arguments, the query, the data or a long random step
  of the address become secrets before the text is shown.

## Containers

`vde-holds` sees and steers containers, and knows no window. It is named for what a ship carries containers in, so that `vde-containers` stays free for the
program that shows them. It speaks the HTTP interface that Docker defined and Podman serves too, over a Unix socket and never over TCP, with a small HTTP/1.1
client of its own: no crate of Docker's and no async runtime. Calls block; whatever goes on is listened to on a thread of its own, and dropping the `Listening`
closes its connection.

- **`Places` offers the sockets that are there**, in this order: the person's Podman, what `DOCKER_HOST` names by `unix://`, the person's Docker, then the
  system's Docker and Podman. An offer says before anyone connects whether the socket is root in all but name (`Reach`). A Podman that is installed with its
  socket off is an offer too, and `podman.socket` is started only when asked.
- **One connection per request**, and the lower of the daemon's version and ours, asked first. Fields that are unknown are passed over and missing ones are
  `None`.
- **Nothing from a socket is taken without a bound**: the head, a body, the depth and width of JSON, a line of a stream or of a log, and the time an answer
  takes. Text for people passes no control characters on.
- **Podman says some things its own way**, and both are read as one: a state that forbids a deed comes as 500, the numbers of a stopped container are refused,
  an event of a volume has no id, and a log of a terminal is not framed.
- **A container is made anew beside the old one**, which is renamed, stopped, and removed only once the new one runs; on any failure it is put back. What to
  create is a pure function, `remade`, of the old container and its old image as inspected: everything is handed back, known or not, except what came of the
  old image or was added by Podman itself. Podman's inspect in Docker's shape does not tell everything, so a container of a pod, one that maps its users in a
  way of its own, or one with secrets is refused rather than quietly changed. It also leaves out that a health check's interval was switched off, which comes
  back as the usual one.
- **Events begin again after a break** from the last one that was heard. A daemon keeps only so many, so `Resumed` tells that what is shown should be listed
  again.
- **A shell inside is opened by `podman` or `docker` themselves** in `vde-terminal`, handed the socket; `vde-holds` finds out which shell is there.

The stand-in daemon of its tests answers over a real socket. The ignored test in `tests/real_podman.rs` runs a Podman of its own, in a folder that it removes
again, and never the person's.

## Printers

`vde-printing` sees and steers printers through CUPS, and knows no window. It speaks IPP 2.0 inside a small HTTP/1.1 client of its own, over the Unix socket
`/run/cups/cups.sock` or another absolute path that `CUPS_SERVER` names, and never to a print service on another computer. Calls block; whatever goes on is
listened to on a thread of its own and ends when its `Listening` is dropped. There is no async runtime beside the one `zbus` brings.

- **IPP is encoded and read here**, not by the crate `ipp`. Of a collection with several values in one member, 8.0 of that crate loses what follows; it knows no
  bound on depth or number, and dropping 100 000 nested collections overflows its stack. Here the body (16 MiB), the values, the depth (16), every text and the
  time of an answer are bounded, control characters and those that turn a line around are taken out, and a value of the wrong kind costs only itself.
- **Nothing fails where there is no CUPS**: lists are empty, and `service` tells one that is not installed from one that does not run. A socket that wakes it
  counts as running. Starting or installing it is left out.
- **Who may is decided by CUPS.** Every request names the person by `PeerCred`, which CUPS checks against the socket, so a member of its `SystemGroup` is never
  asked for a password. Where that way is switched off, the certificate CUPS lays out for that group is shown instead. Any other refusal is `SignInNeeded`; the
  crate neither asks for a password nor knows one. A person's own jobs, choices and default need no rights.
- **What is usual has two owners.** `For::Me` writes `~/.cups/lpoptions`, which every program that prints through the library of CUPS reads. Only the words that
  are replaced change there, also where they were written as options of a PPD; each other line, option and remark stays byte for byte, and the file is replaced
  at once with its rights kept. `For::Everyone` asks CUPS. One's own goes before `/etc/cups/lpoptions`, which is read and never written, and that before the
  service. `LPDEST` and `PRINTER` are not looked at.
- **A choice of everyone is set twice**, as `lpadmin` does it: as an attribute, and as the default in the printer's PPD. CUPS answers with both, and its library
  believes the last one for the sides, which is that of the PPD.
- **A printer is added without a driver** (IPP Everywhere), never shared, by an address of `ipp`, `ipps` or `dnssd`. CUPS asks the printer itself meanwhile and
  takes back one that it could not reach. A name that is taken is refused here first, because CUPS would change that printer and, on failure, remove it.
- **CUPS cannot rename a printer.** `rename` changes what people call it. The name of the queue stays, and with it jobs, choices and what programs remember; a
  program that shows the name of the queue goes on showing the old one.
- **Printers around are found by Avahi, without rights.** CUPS looks only for an administrator and passes over what this computer itself announces, which is
  where a USB printer behind `ipp-usb` stands. `look_as_cups_does` asks CUPS nevertheless, for printers that are plugged in and need a driver. Those are told
  and not added. What Avahi told is added by its name, so that a new address of the printer breaks nothing; CUPS looks that name up by `nss-mdns`.
- **News are asked for and not waited for**: CUPS answers `Get-Notifications` at once, whatever is asked. So a subscription is asked every 2 seconds while
  things happen and every 5 at rest, which in a minute cost neither side 10 ms of processor time. The notifier over D-Bus would save that and tells everybody
  on the system bus the names of all documents. Each time the last event already seen is asked for too, so that its absence tells of events lost or of a CUPS
  that began again. As long as somebody listens, a CUPS that would end itself when idle stays awake.
- **The job of another person** has no name and no owner where CUPS hides them, and is `Hidden`, not guessed at.
- **Nothing of the person leaves the computer** but what CUPS sends to the printer. CUPS is told the name of their account and, for a test page, a title that the
  caller words; the page itself has no words on it.

**The page "Printers" of Settings** (`pages/printers.rs`) draws what a thread has read last and asks for deeds; no call of `vde-printing` is made while it draws.

- **One `Door` leads out**: `vde-printing` without rights, the errand of `vde-helper` and the start of the print service, which is the errand `system` with `cups.service`. Tests and pictures put a
  made-up one in its place. Nothing here installs CUPS or a driver.
- **It listens only while it is seen.** News end as another page is opened or the window is out of sight, and looking around ends already on the page of one printer. Where CUPS keeps news from a person they are not asked for again
  until the page is seen anew. CUPS is asked about cables once each time the page is opened, and refuses that to most people; then a printer that needs a driver is not told of.
- **Each reading has a number, and an older one never takes the place of a newer.** A deed on its way shows what was wished, and a second press on the same thing waits for it. What one chooses for oneself is done in the order it was
  pressed, as it goes into one file.
- **A password not given says nothing and changes nothing.** What was refused or failed says why, for an address where it is typed.
- **Removing through the errand leaves the own default to the page** (`forget_what_is_gone`), as root knows no home.
- **What the network told is text**: cut where it is too long, and never read as markup.

The made-up CUPS of its tests (`stand_in`, for the tests of other crates behind the feature `stand-in`) answers over a real socket, from attributes written out in the tests and from `tests/bytes`, which CUPS 2.4.21 of Fedora 44 sent in
a container; only the names of the account and of the computer were replaced. The ignored test in `tests/real_cups.rs` builds such a container from packages of
the net, without a network of its own, and prints to the pretended printer that CUPS ships. It then runs itself inside as root, on the place the errand uses. It touches neither the print service nor the Podman of the person.
Levels of ink and a printer on a USB cable were only tried against made-up answers.

## Sums

`vde-sums` reckons what a person typed, for the search and `vde-calculator`. It draws, reads and waits for nothing: `reckoned`
takes the text and the `Ways` it is written in (the mark for decimals, how digits are grouped, degrees or radians, how many
digits an answer may take, and the word of a programmer), and `looks_like_a_sum` says whether there is anything to show at all,
so that a name, a number or a word one searches for shows none. `converted` turns an amount into another unit, and
`is_unfinished` tells a sum that is still being typed from a wrong one.

- **Exact where it can be.** Whole numbers and fractions are kept as such, with arithmetic of its own, so `0.1 + 0.2` is
  `0.3`. Roots, powers and logarithms stay exact where the result is a ratio. All else, and what would pass 16,384 bits,
  is reckoned as `f64`, and the answer says so.
- **It never takes long.** A sum is at most 1000 bytes and 64 brackets or signs deep, and large numbers draw on an
  allowance of work. What passes a bound is a typed `Trouble` that says where in the text it is.
- **What binds first**: brackets; `!`, `%` and `²`; `^`, from the right; a unit; a sign in front; `*`, `/`, `mod`, `of`
  and what merely stands beside; `+` and `-`; `<<` and `>>`; `and`; `xor`; `or`; and `in` or `to` once, at the end.
  So `-2^2` is -4, `2^3^2` is 512, and `6/2(1+2)` is 9: what stands beside a bracket is multiplied like any other.
- A function without brackets takes the number after it and the constants that follow (`sin 2pi`); `√` takes the
  number alone.
- `200 + 10%` adds a tenth of 200. Anywhere else `10%` is a tenth.
- A comma between the brackets of `max`, `min`, `gcd`, `lcm` or `root` parts their numbers where the point marks the
  decimals. Where the comma does, `;` or a comma before a space parts them.
- A sum with units answers in the first one. Temperatures that are added count as degrees of the second scale, a month is
  a twelfth of a year of 365.2425 days, and a volume over a length (`l/100km`) is refused.
- **In a word of 8, 16, 32 or 64 bits** every value is cut to the word after each step, so `>>` fills with what the sign
  says, `^` parts bits instead of raising, and what is not whole is refused. A number that is typed and does not fit is
  refused too, not cut.

**The calculator is a card of paper on the bar, with keys below it.** Former sums sit above a hairline and the line being typed sits at its foot with the large answer below it; in Units every row of the list can be typed into and all others follow at once, and in Programmer the bases and grouped bit grid lie inside the same card with word size and sign below it. Each editable line uses `Element::Lettered` over a `TextField`, so selecting, undoing, cursor movement and input methods match every field while typing right-aligned at custom sizes, and keys write directly where the cursor is (a digit or bracket going by what stands before and after it). What was reckoned is kept in `$XDG_STATE_HOME/vde/calculator`, for the person alone, written whole by a thread of its own. Only what was typed and how it was read are written down: the answers are reckoned again when it is read, on another thread, after the window is there.

## Seeing

`vde-seeing` measures how close a coded film looks to its original in planar YUV (4:2:0, 4:2:2 and 4:4:4, in 8, 10 and 12 bits), without opening a window, a
file or a decoder. It takes pairs of pictures in order and measures them in two ways, by XPSNR (`xpsnr.rs`) and by VMAF (`vmaf.rs`). Both give a score by picture,
numbers over the whole film and the lowest sliding seconds (`score.rs`). XPSNR's whole-film number weighs luma six to one against each colour plane, and
pictures that do not differ are told by it as `Equal` rather than an infinite number.

XPSNR weights each block's squared error by how busy that block is in space and in time, so noise in flat or still parts counts far more than the same error in
fine texture or fast motion, and scales its block size and high-pass filter with the picture's resolution and frame rate (held within 0.01 dB of FFmpeg's
`xpsnr` filter). The whole-film number averages the root weighted error across pictures before taking decibels, never the decibels themselves. A higher number
means less visible loss on the same film at the same resolution; it is not a scale across unrelated films, does not catch dropped or shifted frames, and does
not account for HDR transfer curves or wide-gamut display tone mapping.

VMAF guesses what people would say of a film on a scale of 0 to 100, from how much detail is left (ADM), how much information (VIF, at four scales) and how much
the original moves, joined by a support vector regression that was trained on what viewers said. **It looks at luma only**: a film whose colours are wrong scores as
well as one whose colours are right. The integer features and the published `v0.6.1` models are those of libvmaf (`src/vmaf/`, their licence beside them in
`models/`), and come out as its C and AVX2 code has them to the last digit it prints; its AVX-512 code gives slightly other ADM values at some small or odd sizes,
and agrees at every common film size. The sizes start at 33 samples a side, below which the reference reads outside its buffers.

- **Which model** is a question of the screen: `Model::usual` is a 1080p television at three times its height, `telephone` the same seen small, `uhd` a 4K one
  at one and a half times its height. `without_enhancement_gain` is the `neg` form, which sharpening and more contrast can hardly raise; it is the one to compare encoders by.
- **A score is told one picture late**, as motion is the smaller of the change before a picture and the change after it. `report` counts the last one as it stands.
- **Equal pictures need not score 100**, and still pictures score lower than moving ones with the same loss. The number is not a share of anything.
- **It does not know HDR**, other distances and screens than its models', or films unlike those it was trained on (mostly live action and animation, coded with H.264
  and scaled); screen recordings, grain and synthetic pictures may be judged far from what is seen.
- **XPSNR is the better question** where colour matters, where two near-lossless codings are told apart (VMAF sits at its ceiling), where the film is HDR, and
  where a number has to mean the same error rather than the same opinion.
- The v1 models that libvmaf 3.2 brought, and recommends over these, need banding, colour and newer motion features, which are not measured here.

## Weather

`vde-sky` finds places, fetches and keeps forecasts from Open-Meteo, reckons the moon locally, converts units and turns a forecast into short sentences,
without opening a window. It uses `vde-fetching`'s small `Requests` door (TLS, proxies, trust, size cap, timeout and cancellation) rather than an HTTP client
of its own.

- **What is sent to whom.** Nothing is sent automatically and no location is ever queried from the machine. Searching for a town waits for a pause in typing
  (`SearchDebounce`, 300 ms) and sends only the typed text, the language code and `User-Agent: vde-sky/<version>` to `geocoding-api.open-meteo.com`. Fetching
  a forecast or air quality rounds latitude and longitude to 0.1° (~11 km) before they leave the computer and sends only those rounded coordinates, the fixed
  metric variable list and `User-Agent: vde-sky/<version>` to `api.open-meteo.com` and `air-quality-api.open-meteo.com`.
- **Units and time.** Open-Meteo is always asked in one fixed metric set (°C, km/h, mm/cm), and `Units` converts for display (°C/°F, km/h, mph, m/s, kn;
  mm/cm/in) with a default from `LC_MEASUREMENT` as `vde-words` knows the region. Local timestamps are resolved in the place's IANA time zone so fall-back
  ambiguous hours stay distinct, spring-forward gaps do not fail, and polar days without sunrise or sunset yield `None`.
- **Cache and pace.** The last answer for each rounded place lies in `$XDG_CACHE_HOME/vde/sky` in a versioned, CRC32-checked `postcard` file (at most 512 KiB
  each, 64 places kept), written to a temporary file, synced and renamed so a crash never leaves half a file, and validated on read as if a stranger wrote it.
  Version 3 keeps official warnings, when they were fetched, and whether the warning check was complete alongside the forecast; version 1 and 2 files load
  unchanged.
  `RefreshPolicy` waits at least 30 minutes between automatic fetches (sooner only when asked), backs off exponentially after failures (1 minute up to 30 minutes,
  honouring `Retry-After`), and asks nothing while offline.
- **Official warnings.** Routed by the place's ISO country code; where a place has none or its country has no supported service, nothing is asked. Every request
  sends `User-Agent: vde-sky/<version>` and nothing more (no e-mail address, name or repository), and follows the forecast's `RefreshPolicy`. Places in the same
  MeteoAlarm country share one parsed Atom feed within `REFRESH_INTERVAL` (`vde-fetching` does not expose conditional `ETag`/`Last-Modified` requests). Checked
  against each service's own documentation on 2027-01-02:
  - **United States (`US`)**: National Weather Service (`https://api.weather.gov/alerts/active?point=<lat>,<lon>&status=actual`, GeoJSON, public domain; docs at
    `https://www.weather.gov/documentation/services-web-api` require a unique `User-Agent`, recommend a contact, and enforce unpublicised rate limits). Sends
    0.1° rounded coordinates and `User-Agent`.
  - **Europe (39 MeteoAlarm member countries)**: EUMETNET MeteoAlarm country Atom feeds (`https://feeds.meteoalarm.org/feeds/meteoalarm-legacy-atom-<country>`)
    and their linked CAP 1.2 XML files (docs and terms at `https://meteoalarm.org/en/live/terms-and-conditions`, CC BY 4.0 equivalent: keep warning text
    unmodified, show time of issue, and name the national meteorological service and EUMETNET – MeteoAlarm). Sends only the country slug and `User-Agent`.
  - **Canada (`CA`)**: Environment and Climate Change Canada MSC GeoMet OGC API (`https://api.weather.gc.ca/collections/weather-alerts/items?f=json&bbox=<lon>,<lat>,<lon>,<lat>&limit=20`,
    GeoJSON with bilingual English/French text and polygons; docs at `https://eccc-msc.github.io/open-data/usage/readme_en/`, ECCC Data Server End-use Licence,
    contact only above 86 400 requests/day). Sends 0.1° rounded coordinates and `User-Agent`.
  - **MET Norway (`api.met.no`) is left out**: its Terms of Service (`https://api.met.no/doc/TermsOfService`) require a contact address, website or repository in
    `User-Agent`, which VDE never sends. Norway (`NO`) is served through MeteoAlarm instead.
  - **Strangers' data and areas.** Atom feeds are streamed with pure-Rust `quick-xml` (up to 16 MiB and 32 768 entries, rejecting DTDs, depth > 32, and truncated
    feeds whose depth is non-zero at EOF) and pre-filtered by polygon or geocode before fetching any CAP 1.2 XML (only from the feed's own origin, most severe
    first, up to 32 files). CAP XML is parsed with pure-Rust `roxmltree` with DTDs and external entities disabled; JSON and XML enforce bounds on size, nesting
    depth (32), item counts, polygon vertex counts, character lengths and total cached warning size (256 KiB). HTML tags are stripped and only `https://` links
    are kept. A CAP 404 or 410 is treated as a withdrawn warning; any other CAP failure, more than 32 matching CAP files, or a code-only feed where the place falls
    into no known region marks the result incomplete. Incomplete or failed warning fetches never lose the forecast and merge/keep earlier unexpired warnings.
    Tests, exercises, drafts and non-public messages are dropped; updates replace referenced alerts, cancellations remove them, duplicates across languages or
    sources collapse to one, and expired warnings disappear locally without asking the network. An area is decided by polygon (including across the date line),
    circle or region code, never by guessing from place names; all polygon checks (NWS, ECCC, CAP and EMMA) apply a 0.06° (~6.6 km) border margin so a place
    rounded to 0.1° near a border is not missed. For MeteoAlarm countries that issue geocode-only CAP files, `vde-sky` maps rounded coordinates locally to
    `EMMA_ID` regions and their aliases (`WARNCELL`, `NUTS2`) using a compact table (`crates/vde-sky/data/emma_regions.bin`, ~254 KiB, regenerated via
    `cargo run -p vde-sky --example build_emma_table -- <geocodes.json> <aliases.csv> crates/vde-sky/data/emma_regions.bin` from EUMETNET MeteoAlarm's CC BY 4.0
    geocode files at `https://gitlab.com/meteoalarm-pm-group/documents`, Douglas-Peucker simplified and quantized to 0.01° / ~1.1 km). Of the 39 MeteoAlarm
    countries, 30 are in the EMMA table, 3 emit CAP polygons (`CH`, `GB`, `NO`), and 6 have neither EMMA table entries nor confirmed CAP polygons (`AD`, `EE`,
    `IL`, `LU`, `SE`, `UA`; code-only feeds for them report warnings as incomplete rather than none).
- **Sentences and moon.** `describe_now`, `describe_part`, `day_parts` and `describe_day` are pure functions over named thresholds using `vde-sky`'s Fluent
  catalogue. `moon_at` computes moon phase and illumination locally from the timestamp.

`vde-weather` is the window over it: the places at the side (each with a small soft curve of the next 24 hours, collapsing to a 52-wide icon rail below 720) with Settings at the foot, and on the page a single 24-hour drawing (temperature curve cached once per forecast, rain or snow bars, night shading, wind, and an hour hint when pointed at or stepped through with Left and Right), the 7-day range bars beside the current facts, day drill-down back into the same 24-hour line, an Air and pollen page where air quality is known, search previews before adding a place, and the source in the foot.

- **Places are settings.** They lie in `[weather]` of the settings file, with the units somebody chose, optional country code, and coordinates at tenths of a
  degree by their very type, so that whatever else comes to show the weather reads the same list and nothing finer than what is sent is ever written down.
  Places saved without a country code are resolved once against the geocoding service in the person's language by matching their rounded coordinates and written
  back to settings.
- **Nothing is waited for where the window is drawn.** One thread reads what is kept and then asks, one request at a time and the opened place first; each
  search has a thread and a way to be stopped of its own; the places are written by a third. A place is asked about again when `RefreshPolicy` allows it,
  and only while the window is open.
- **Official warnings in the window.** Active warnings mark the place in the sidebar and stand above the day for the opened place, ordered by severity then time,
  with severity told by both sign and word. Unfolding a warning shows its full text, instructions, issuer, source and `https://` link (opened only when pressed).
  New severe or extreme warnings are announced to screen readers once; expired ones vanish as their time passes without network traffic, offline kept warnings
  show when they are from, and when a place has no warning service or warnings could not all be checked, one quiet line says so (distinguishing unknown or
  incomplete from checked with no active warnings).
- **A drawing says what it shows.** The day of 24 hours is walked with the arrows, and a screen reader is given it as a list of hours in words.

## Drives

`vde-drives` does what `vde-disks` shows. UDisks does the work and asks for permission. Nothing in it is run as root by VDE.
What the system runs from is left alone. A partition below a lock, volumes, RAID or a pool of ZFS does not say so itself, so the way from it up to what is mounted or swapped to is
followed through `holders` in `/sys/class/block` (`machine.rs`).

- **What the system runs from is never touched.** A part that holds `/`, `/home`, `/boot` and the like, or swap that is used, is refused before UDisks is asked at all.
- **What UDisks does goes on without a window**, as it is a service. Its jobs are read along with the drives (`job.rs`), whoever began them.
- **A part is made smaller from the inside out** and larger from the outside in: its files, the lock around them, the part. Before it is made smaller its files are put
  in order, which their own tools ask for.
- **Mounted at start** is a line of `/etc/fstab` with `nofail`, so that a drive that is missing holds no start up. Turned off, a line stays and is only told `noauto`,
  so that what somebody else wrote into it is not lost.
- **An image is written and read back** before it counts as done, packed ones (`.gz`, `.xz`, `.zst`, `.bz2`) unpacked on the way. Every 32 MiB is written out for good, so what is
  told of it is true for slow sticks as well. An image that is saved leaves out what is empty, and says how much could not be read.
- **A disc that starts nothing as it is**, such as that of Windows, is put onto a stick file by file (`starting.rs`): one FAT32 part, from which UEFI starts. What is larger than 4 GiB
  is split into `install.swm`, `install2.swm` and so on (`wim.rs`), which setup reads by itself. Computers without UEFI do not start from it.
- **A setup that is packed as one piece** larger than 4 GiB (`install.esd`) cannot be split. The stick then gets two parts: a FAT32 one with what starts (all but `sources`, and `sources/boot.wim`), and
  one of NTFS, or exFAT where NTFS cannot be made, with the whole disc, where setup looks for its files. Windows sees the second part of a stick since 10 (1703).
- **A part is moved** (`moving.rs`) by carrying its bytes and then changing where its entry in the table begins (`layout.rs`: GPT with both its copies, and the four parts of an MBR), as UDisks would make it
  anew and wipe it. Identity, name and kind stay. It goes in pieces no longer than the way it moves, each written out, read back and then noted, so a piece that was cut off can be done once
  more. So a move over itself that is cut off goes on from the note in `~/.local/state/vde/drives/moves`, and the page of the drive offers that and nothing else with its parts. While
  the old place is still whole it begins again instead, as another program may have written there since. Such a move cannot be stopped. One to a place wholly
  beside the old one leaves the old one as it was until the table is changed, and can. Meanwhile the table never names a place that looks whole and is not: onwards it is changed first, back last. A move is done only
  once the kernel and UDisks both say that the part lies at its new place, as what is written at the old one would be lost. Files of Windows are told where they begin now. Every part of the drive is closed for it, so a drive the system runs from offers no move, nor does a part within a part.
- **A drive erases itself** by its own command (`erasing.rs`): ATA Secure Erase, NVMe Format and NVMe Sanitize, through UDisks. Only what the drive says it can is offered, never for a drive
  that is plugged in from outside, as what lies between may not pass it on, and never where other drives of the list are in the same device, as it would take them along. Its name is typed each time, also when it
  is empty. What the drive says of how long it takes is told, and what a power cut does: ATA may leave it locked, Format has to be done again, Sanitize goes on by itself.
- **How fast a drive writes** is measured after reading, in a file without a name (`O_TMPFILE`, or one whose name is taken away at once) on a part that is mounted and may be written to, past the
  memory (`O_DIRECT`), with bytes that cannot be squeezed: a quarter of what is free, 1 GiB and eight seconds at most. Where nothing is mounted only reading is measured.
- **Permission is asked once.** Entries in `fstab` and `crypttab` are only touched, which UDisks asks for separately, when a part has one there. Otherwise a part
  is closed and locked first and then emptied.
- **What was begun belongs to the process and not to the window** (`bench.rs` of `vde-disks`). It holds the process open once the window is closed, is told to the
  taskbar as `Ongoing`, and shows again in the next window. Its end is said in the window if there is one, else as a notification.
- **An edge that is dragged only drafts.** The strip in `vde-disks` lays the parts of a drive out to scale (`draft.rs`). Dragging an edge, pushing a part or typing a size changes a `Draft`, which holds the same
  `Resizing` or `Moving` as the question does. Only the question begins anything, with what the draft holds, and a draft falls away as soon as the part it is about looks different.
- **What is not empty is only erased once its name was typed.** Drives the system runs from offer neither that nor an image to be written.
- **A drive counts as worth watching** when it says so itself, when the life it was rated for is used up, or when it had errors.
- **The health of a drive is kept over the months.** The session runs `vde-disks --watches`, which has no window. It reads the numbers a drive tells UDisks every six hours, and
  at once when its state changes, and keeps one set a day for two years in `~/.local/state/vde/drives` (`history.rs`), of which the page of the health draws a curve for each number. A drive that gets worse is told of by one notice for each time it does:
  when it says that it is failing, when its errors more than double, and when the life it was rated for is used up. Being warm is none of these.
- **The last two tests of the speed of a drive are kept** in `~/.local/state/vde/drive-speeds` (`measured.rs`), so that the new one is drawn above the one before.
- **It is tried on drives that are made up.** `cargo xtask drives-test` does all of this in a virtual machine, and tries `vde-keeping` there too. The tests are not even built without the feature
  `throwaway-drives`, and refuse to run anywhere else, since they empty drives.

## What fills a drive

`vde-space` shows what fills a drive or a folder as five rings (`Shape::Wedge`) that are the whole page, beside a list of what lies in the folder.

- **One layout for what rests and what turns** (`rings.rs`). The tree is always laid out from its root, and an `Eye` says which share of the circle and how deep it is looked at. Opening a folder moves the eye from
  where it was to where that folder is the whole circle, so every part goes from its old place to its new one. The eye goes by a `Spring` of the toolkit, and nothing wakes once it is there.
- **Never more parts than can be seen.** Children are sorted by size, so the first of which less than 1.5 would be seen takes all after it into one part. What lies outside of the eye is not walked.
- **A wedge costs only the pixels it covers.** `Shape::Wedge` names the square around its whole circle, and the vertex shader (`shape_corner`) draws only the box around the wedge itself. A filled wedge with a `dash`
  has corners as round as that, and one with an `edge` below 0 leaves as much free at both sides: `Sketch::part_of_a_ring` writes both.
- **The colours of the rings are those of `vde-theme`** (`rings.rs` there): the first is the accent, the others lie at fixed angles from it, and each ring further out is nearer to the ground. Words on them are made
  legible at 4.5 whatever lies under them.
- **The pointer is heard by the app itself**, through `App::hears`. Only another part under it draws anew.
- **Counting never holds up the window.** Worker threads read entries relative to open directory descriptors (`RawDir`, `statat` with `SYMLINK_NOFOLLOW`, `openat2` with `NO_SYMLINKS | BENEATH | NO_XDEV`), count disk blocks, count hard links once via sharded inode tracking, skip other filesystems unless asked for, record unreadable folders by count and name, fold small children to keep memory bounded, and send snapshots about four times a second.
- **What is found can be acted on at once.** Drilled folders, "Show in Files" (`vde-files --show`), and undoable "Move to trash", of several at once (`vde-work::Work::Bin` / `Work::Undo`), work while scanning and once finished.

## What runs

`vde-load` reads what each process uses, for `vde-tasks`. One look at 700 processes takes about 13 ms on a thread of its own, once a second while somebody looks, and less where a page shows
less: a page says what it shows (`Tasks::wants`, a `Wants` of `vde-load`), and what no open page shows is not read. What a card does
is told by its driver, and where it tells nothing, by adding up what each program had it do. A card that sleeps is asked nothing but whether it does, as a question would wake it.

- **A program is where it was begun**: the scope or service of systemd its processes are in, which `vde-begin`, Flatpak and other desktops name after it. What is in none
  goes with the first program above it, or stands for itself.
- **Processor** is a share of the whole machine, **memory** is what a process has for itself, without what it shares with others and with
  what of it was swapped out, and **disk** is told for the person's
  own processes alone, as the kernel keeps the rest to itself.
- **Graphics** come from the `drm-` lines of `fdinfo`: the busiest engine of a card counts. Which files of a process are a card is looked up a moment after it is first
  seen and every 16th time after, as that is the slow part. NVIDIA's own driver tells nothing there.
- **The network of each app** is counted in the kernel (`vde-traffic`), as nothing that may be read without root is honest: `tcp_info` knows no UDP, so no QUIC, calls or
  games, and forgets a connection as it closes. Two programs of 40 steps (eBPF, `cgroup_skb`) hang at the slice of the one who asks and add the length of each packet to a table, by the
  group and the cookie of its socket. They are written step by step in `program.rs` and loaded by `aya`, so neither C nor a compiler for BPF is needed. They read no packet, change none, and see
  nothing of other people or of services of the system, as those are in other slices. TCP and UDP, both kinds of addresses and connections of milliseconds are counted, as IP packets are long
  (so with their headers, a few in a hundred more than what was in them). What stays within the computer is left out. Through a VPN an app counts once, as what it gave to it.
  - **Who may** is a line in `/etc/vde/network-of-apps`, which `vde-helper network-access` writes once an administrator agreed (the switch on the page of the network). `vde-helper network` then needs no
    password: it is told who asks by `pkexec`, looks them up there, takes no word from them, and ends on any. Once it counts it holds one right alone, `CAP_BPF`.
  - **It counts only while it is looked at**: on a list that has room for its column, on the page of an app, on that of the network, or with the details sorted by it. Ten seconds after that, and at once as
    the window is put away, its pipe closes, the helper ends, and the kernel lets go of the two programs with it. At rest there is nothing.
  - **A socket is given to its process** by `vde-load`: the only one of its group, else the one that holds it (`sock_diag` tells cookie and number, `/proc/<pid>/fd` who has it), looked for
    once as a socket is first seen and only among the processes of that group. What was closed before anybody looked goes to the process of that group that moves most, so the sum of an
    app is exact and only its split over its processes can be off. Processes of others show "–", as with disks.
  - **What it costs**, measured in a virtual machine: 0.16 to 0.4 µs for each packet the card hands up. At 125 MB/s over TCP, whose packets come merged, that is 2.3 ms of a second, and 0.1 ms more for the
    helper (1 ms with 300 sockets). Datagrams of 1.5 kB that nothing merges take 14 ms at that speed, and less than 10 below 85 MB/s. A packet socket took 22 to 72 ms for the
    same TCP, and would have had to read the heads of everybody's packets.
  - `cargo xtask traffic-test` tries it in a virtual machine with a network that is made up, and refuses to run elsewhere.
- **A process is a number and when it began.** It is ended, paused and given a priority through a pidfd that was opened and then compared with that, so a number
  that was given to another process is never hit.
- **What is another person's is changed by `vde-helper`**, which asks for the password: processes are ended, paused and given a priority, and services are turned. Which services
  of others run is told by the groups their processes are in, which anybody may read. The helper runs `systemctl --user` as that person, so nothing of theirs is run as root.
- **The threads** of a process are read from `/proc/<pid>/task` once a second on a thread of their own, only while their list is open and the window is
  not put away. Their share of the processor is of the whole machine, as that of a process is.
- **The past** is kept by the second for five minutes and by twelve seconds for an hour. What was not read while another page was open is kept as unknown, and a curve goes on over it.
- **A drive and a card of the network** are told one by one (`Drive`, `Link`): what each moves, how much of the time a drive works, and what is free on what is mounted from it.
- **A curve** goes through averages over fixed spans of time (`graph.rs` of `vde-tasks`), two seconds each in the small graphs, and ends at what was seen last, in the same second as the
  number beside it. Only its last five seconds still change their shape, all before them only slides. `soft_graph` of `vde-toolkit` draws it as a picture, which is kept and sent again only if a pixel of it changed.
- **A row is a place, what it stands for is not.** The rows of a list are laid out anew with each look (`rows.rs`), and what is chosen, unfolded or acted on is kept as a `Subject`: an app, a window,
  a process with when it began, or a person. So the chosen row stays chosen wherever the order takes it.
- **The efficiency mode** is the lowest priority (19) for every process of an app. Going back needs the password where the kernel does not let a person raise it again.
- **Who is signed in** is told by logind, asked for only while the page of users is open. Logging oneself out first lets what goes on come to an end, as the start menu does; another is logged out by
  logind, which asks for the password.
- **Startup apps** are the entries of `Beginners` of `vde-programs`, read and turned on a thread of their own once the page is opened.
- **The window never reads.** A thread looks (`watch.rs` of `vde-tasks`) and hands over what it saw, services are asked for on one of their own, and icons are
  looked for on another, so that it opens and is moved at once on a machine that hardly answers. Nothing is read while the window is put away.
- **A program is known by its windows too.** The compositor says which process a window is of (`process` of `vde_window_v1`, never for one of X11, whose
  process would be Xwayland), and `vde-tasks` hears of windows as a program of the shell does (`vde_lookout_v1`). What has a window is a program, the rest works in the background,
  and the parts of VDE and of the system are one row each.
- **"Close" asks the windows to close, "End task" stops every process of a program** at once and says first that work is lost. Neither is offered for the desktop itself
  or for what belongs to somebody else.
- **Services** are those of the person's own systemd and, on a tab of their own, those of the system, which are read over its bus by anybody and changed with the
  administrator's password. One that failed is said first, and how many did stands in the sidebar. What needs the password is marked with a lock.
- **The log of a service** is `journalctl --follow` in the export form, read on a thread of its own and handed over in batches, the newest 5000 lines kept. The
  reader is ended once the page is left or the window put away. The list stays at its end while it is there (`App::stays_at_the_end`), so that one who
  scrolled back to read is left where they are.
- **A narrow window** (below 720, or wider with larger text) folds the sidebar to its signs and small graphs, and a page lets go of what is worth least: columns of a
  table as the name needs their room, always keeping the one sorted by, and what stood beside something goes below it. It goes down to 480.

## Drawing

One renderer serves the compositor and every client.

**There is no swapchain.** Images are allocated by Vulkan with a DRM format modifier and exported as
dma-bufs. The compositor puts them on a plane through KMS, with a fence that says when the GPU is done, and a
client attaches them through `linux-dmabuf`. So neither GBM, nor
EGL, nor libwayland is linked, and VDE decides when a frame is shown rather than a driver's queue.

**A card is drawn for by its own GPU**, and by the one that wakes least where that GPU cannot draw.

**A screen has two images**: one is shown while the other is drawn. A third is made only while frames take longer than a beat
(see Frames). What the KMS state held before VDE, a colour
table or a cursor of another desktop among it, is cleared when a card is taken.

**A painter owns only the images it draws into.** A screen or a toolkit window owns two exportable images, one shown
while the other is drawn. A capture read back to memory owns one plain image with no DRM modifier and no export, so
drawing and reading back work on any Vulkan 1.3 driver, lavapipe among them, without the sharing extensions the desktop
needs. A capture drawn onto a program's own memory owns none. Dropping a painter waits only on its own fence, never for
the whole GPU.

**What programs show is kept by each card for itself**, and drawn in the working space as everything else is.
The state of windows, `Shell`, knows of no GPU, and is tested by a client in the same process.

**What a program drew with the GPU is shown from where it is**, without a copy, and is lent: the program has it
back once no frame that shows it is under way. The layouts offered are those the GPU of the first card with a screen can
read, and programs stay with that card while it has one (`card_to_draw_with`): a card without a screen lays pictures out in
ways that another may not read.

**What one GPU drew and another cannot read is copied for the other's screens** (`across.rs`). The card that reads the picture
copies it as it is, in rows and without changing a bit, into memory both can read (`Parcel` in `vde-vk`), and the other imports
that and draws it as any picture. Nothing is asked about a picture before its layout is known to be one the card reads, as Vulkan
allows no import of any other, and where every card reads it, or the window lies on the screens of cards that do, nothing is copied.
- **A commit waits for its copy as for the program's own drawing.** The shell is told which surfaces are to be carried over and holds
  each of their commits until the copy's fence is reached (`shell/across.rs`), so size, colours and picture change together on all
  screens and no frame waits. A copy is made once for each commit, however many cards show it, and only of the rows that changed
  since that memory was last filled. The program has its buffer back as if there were one card: the other card's frames hold the
  copy and not the buffer.
- A window that comes to a screen of the other card is copied wholly and appears there once that is done, a beat later as a rule. A window that is
  covered there is copied too, so that it is there when it is uncovered. One that lies on none of those screens any more, or whose screens
  are dark or belong to another console, is not, and its copies are let go of.
- **What is captured on a screen counts as shown on it**: a window filmed or captured alone, and what the first picture of a screen shows at rest, is
  copied for the card of that screen as long as the capture waits or the session runs, also where none of its screens shows it. Such a picture
  waits for the copies that are on their way, and goes on without one that cannot be had. A film of a screen shows what the screen shows, waits
  for nothing and has another picture once a copy is there. Drawing the capture with the card that reads the window would not do: the memory it goes
  into is made for one card, and a window and its dialogs may be drawn by several.
- **Who films is told the card that draws the pictures** (`shell/cards.rs`): a session names the device and the layouts of the card its screen hangs on, for a
  window that of the screen its middle lies on, and is told them anew once that is another card, as it is a new size. Memory laid out otherwise is refused with
  `buffer_constraints`, a picture that was already asked for too. `linux-dmabuf` takes every layout a session ever named beside those programs are told, so that memory
  made a moment too late cuts nobody off. The older protocol names no device and no layouts. So it offers memory of the card only where that draws on every layout the
  programs' card does, and shared memory always. `vde-cast` keeps the GPU it opened first and lends in what both cards share, else it goes on in shared memory, and a film in YUV
  in RGB. `vde-film` does so too, but parts what it takes into YUV itself.
- **A program is not told the layouts of the card whose screen its window lies on**, as what both reach is rows and lies in main memory where the cards cannot reach into each
  other's: an RX 9070 XT draws once over a whole 4K picture in 0.3 ms in a layout of its own, in 0.4 ms in rows and in 1.6 ms in rows in main memory (tried without a second card), and each
  further layer costs as much again, where the copy takes 1.2 ms once and only for the rows that changed. What fills a screen of another card is told what the plane there takes, with that card as the target.
- A window has five copies at most. When all are still being read, the commit goes on without one, and the other card keeps
  what it showed until one is free.
- **Where the other card cannot take the memory, or none can be lent, the copy goes through the processor**, as a picture written into
  shared memory does. That holds for the card that copies until it is opened anew. Only a picture that no card reads, or
  that cannot be copied either way, is left out, which the log says once for each window.
- A copy is never put on a plane. Only the card that reads the program's own memory shows it as it is.
- **A card that is lost does not stop the others.** With more than one, it is opened anew by a try every 200 ms between which the others draw,
  and let go of after five seconds. The others keep the copies they show and ask for new ones once it is back.

A Radeon RX 9070 XT copies all of 3840 by 2160 pixels in 1.2 ms in eight bits and 2.4 ms in half floats, and 100 rows in 0.1 to 0.2 ms, whatever
the layout; asking for it takes the processor less than 0.1 ms. Tests hold every layout it offers in every format to the bit on lavapipe,
which stands in for the second card. What two real cards make of it nobody has seen yet.

Two screens, or a screen and the measuring of light, may read one such picture in submissions that do not wait for each
other. Taking it from the foreign queue and giving it back therefore name the stages that read it, the fragment shader and,
on a queue that computes, the compute shader (`stages_that_read_pictures`), so that each change of its layout comes after the
reads before it. An upload names both as its readers, and what is copied for the processor to read is made visible to it.

**A film in YUV is two pictures over one memory**: its luma and its colour at half the size (`R8` and `RG8`, or `R16` and
`RG16`), each with its own barriers, and drawn by a pipeline of its own, so that RGB takes no longer way. Vulkan's own
conversion is not used, as no test could hold it to `vde-color`. Offered are the modifiers both planes can be read in with
one plane each, so those with a compression plane beside them are not. NVIDIA's VA-API driver hands over each plane in a file
of its own, so `DmaBuf` may hold a second one (`memory_of_colour`), both count for the program, and a commit waits for both.
Each of the two pictures imports the file for itself, as a memory of its own, so a card that asks for one for each has it.
lavapipe names no DRM node and so shares no pictures, but where a test opens it as the second card (`device_without_a_node`); tests fill such pictures from memory, behind the feature `stand-ins` that
only tests turn on.
What the card's decoders make of H.264, HEVC, VP9 and AV1 is held to `vde-color` in every pixel by a test that takes their dma-bufs
from GStreamer and reads the same film decoded by FFmpeg without the card. `unixfdsink` asks for no video metadata, without which
VA-API's decoders give no dma-buf, so `glupload` stands before it to ask. On a Radeon RX 9070 XT they give one tiled layout and
refuse `LINEAR`.

**Films the GPU writes and lends are one picture of two planes** (`filming/parted.rs`), `G8_B8R8_2PLANE_420` or its sibling of ten
bits, in a memory of its own, and each plane is written through a view of its own. Cards ask for that memory for each picture that
is shared (RADV always, NVK when it is tiled), which two pictures over one memory cannot give. Writing is allowed on the formats of
the planes and not on that of the whole, hence `EXTENDED_USAGE` and the list of formats. Where a card does not take a layout that
way, two pictures lie over one memory, but only if neither the layout (`DEDICATED_ONLY`) nor the picture itself
(`requiresDedicatedAllocation`) asks for a memory of its own. A layout that goes neither way is not offered, and the film goes out in RGB.
The colour begins with a whole row, as Intel's media driver counts its place in rows: where the driver puts it elsewhere, the picture
is laid out again with the colour moved, and if the driver does not take that, it stays where it was. `Parting` holds the film, and the
picture it is made of, until the GPU is done. On a card with dma-buf, drawn tests of
`vde-render` draw and part into lent memory in every layout, take it back and compare every pixel, and give the planes to the
card's own encoder through GStreamer. One of them runs the others under the validation layers and fails on any word of theirs.

**A picture of a program is never read past the end of its file.** RADV imports a file that is too short without a word, so
`imported` looks itself: the last byte of every plane, as the driver lays them out, has to lie within the file
(`bytes_read_of`). What a card may ask for beyond that is padding to its alignment, which a file need not have.
Where a plane does not say how large it is, or the card asks for more than padding, all it asks for has to be there. The memory is still
imported as large as the card asks, since Vulkan allows no less for a picture's own memory, and ANV refuses a file shorter than that by itself.
On a Radeon RX 9070 XT no picture that GBM made in a named layout (1566) and no plane of VA-API's (464), from 1x1 to 8K, was short by a byte.

**A window of ours is handed over before it is drawn.** The fence of its frame is put into the memory of its sheet (`is_drawn_once` of `vde-vk`),
which a compositor waits for, ours as KWin. Where the kernel does not take it, and with NVIDIA's own driver, the window waits for the card itself.

**No frame waits for a program.** A commit is taken on once its picture is drawn, which the kernel tells by a
timeline of the program's or by the memory itself. Until then the window shows what it showed, and later commits
wait behind it. A window waits for the parts that were committed before it. A fence is waited for no longer once it is
reached, even while its picture waits for a beat or a time, as a reached fence stays readable and would keep the loop awake.

**Places and sizes are the same on every screen**, and `Scale` turns them into pixels last. It is kept in parts of
120, as programs are told it. A window is as many pixels large wherever it is, so what a program drew for its scale
is shown pixel for pixel. A screen takes the scale the settings name, or one by its real size: larger for a dense
screen, and less so for one that is looked at from closer by.

**Letters are shaped once** for their size and place within a pixel, and kept together on one sheet that every line
of text is drawn from. Text is mixed with what is below it in light, as all else is, which alone would make it thin
on a bright ground and heavy on a dark one, so its edges are weighed by how bright its ink is.

**A text is one stroke and not one for each letter** (`Text` of `vde-vk`). Where its letters lie is kept from picture to picture (`KeptLines` in
`lines.rs` of `vde-render`) by what it is made of: the words, the voice, how they are set, where they begin across the screen and, where their colours are
worked out with them, those colours. A glyph is drawn at a quarter of a pixel, so a text that is moved by whole pixels keeps its marks: how far down it stands
is no part of the key unless a mark of it leaves the baseline, and how far across none unless a glyph lies within a hair of the next quarter. Nor is the one colour of an
ordinary text, so what is scrolled, slides or fades is only moved and coloured. All of it goes once the person chooses other fonts, and the places on the sheet once
there is another sheet. Kept is what was drawn of late and 16 000 letters beside it, some 2 MB. A mark is known by a number, given
when it is first met, and past 64 000 marks all of them, the texts and the sheet begin anew together. Of the sheet only the rows are sent
to the card that new marks were put into. A text that lies wholly outside of what it is cut to is left out. One that
is where it was is neither looked through nor sent to the card again (`Held`), and two that differ are compared letter by letter, so that a key tells no more of the screen than it changed.

**What words measure is kept, the page itself is not.** Laying out a page again is hardly more than asking how wide its words are, a paragraph once for each word and each
container around it. So every renderer keeps the widths and the lines a paragraph was wrapped into (`Widths` of `vde-render`), for each scale, by the text, its size and
weight and, of lines, by the width and how many there may be at most, for the last four widths. All of it goes when the person chooses other fonts, which a count in `Fonts` tells
without its lock, and at 4096 texts or 256 KiB. With that the page of settings of `cost.rs` is laid out in 5 µs and drawn to shapes in 0.1 ms on a Ryzen 7 7700, so nothing
of a page is kept from one picture to the next, and none can be out of date. `what_a_window_costs` in `cost.rs` of the toolkit times every kind of page (`cargo test --release -p
vde-toolkit --lib -- --ignored --nocapture what_a_window_costs`, and `COST_OF=terminal` before it for some of them).

**A window of the toolkit draws its own bar, edges and shadow**, and hands a picture over only once the GPU is done
with it, so no compositor waits for it.

**The pointer is drawn as a window is**, last and by VDE itself until the program below it brings a picture of
its own, so there is one to see where no program runs.

**A frame is two passes.** Quads are laid over each other in light, in an image of half floats, and then the
whole is corrected for the display. Mixing colours after they are encoded would give wrong ones. What falls between two levels of the
display is shown as a fine mixture of both, always the same at the same place, so that a dark gradient or a blur shows no steps. What is a
whole level already, as every pixel of an ordinary picture, stays as it is to the bit.

**A picture made smaller is averaged in light** (`screen.slang`). A picture shown texel for texel or larger is mixed by
the sampler, in the signal. As soon as more than one texel falls on a pixel either way, each look takes its four texels
itself, decodes them to the working space, premultiplied by their alpha, and mixes them by the weights the sampler would
use. A look stands for up to two texels each way, up to eight looks each way, and the light past what a screen reaches is
rolled off texel by texel. Mixing the signal would make fine detail too dark, black and white dots by turns giving a fifth
of the light of white and not half, and doing it only past a shrink of two would make a window change its brightness as it
glides into the overview. In YUV the four are of luma, and the colour is looked at once between them. On a picture of
3840 by 2160 the Radeon RX 9070 XT draws six windows of that size at a third in 1.6 ms, where mixing the signal took
0.6 ms, six of 1920 by 1080 at a third in 0.5 ms (0.3 ms) and one of 3840 by 2160 at two thirds in 0.4 ms (0.3 ms), 0.25 ms
of each being the frame itself.

**Only what changed is drawn.** The painter remembers what it laid down for the last picture and compares: what moved, came,
went or shows something else makes up at most four areas, and only those are cleared and laid anew, in the picture of light and
in the image that is shown, which also catches up with what it missed while the others were, each keeping its own account of that. That is one place for all: a screen and
a window of the toolkit go through it alike, of a client the rows are known that it damaged in each of its last eight commits
(`Content`), and the toolkit tells the compositor its areas. A picture drawn in part is the same, to the bit, as one drawn as a
whole, which a test does with 160 made up ones. At 3840 by 2160 a line that changes takes a ninth of the time of the whole. The same parts are told to
the screen (`FB_DAMAGE_CLIPS`), so that a panel that refreshes itself reads no more, and to who films it by `ext-image-copy-capture`.
What a program says again as it already was is no change (`stale_once_applied`): a game whose window is committed after each of its
pictures is shown once for each, and only on its own screen. So it is with a parent said again (`belongs_to`), which Wine does after each
picture and which holds at once, without a commit.

**What is hidden is not drawn.** Before a scene is drawn, what lies wholly behind one opaque thing above it is left out of it
(`Scene::leave_out_what_is_hidden`), and so is what lies beside the screen, so a video behind another window or on another screen
costs no area, its buffer is not borrowed and its light is not measured. A screen that borrowed a buffer of a window it does not
show would keep it until it is drawn anew, which nothing of that window has it do, and a program that waits for the buffer would
stand still. A flat rectangle without see-through hides, and so does a picture whose
program says it is opaque, only as far as the whole pixels it surely covers: a rounded window hides the two bands clear of its
corners, and several things that hide something only together do not count. What a blur reads stays unless something between
it and the blur hides it, and there a `Within` reaches to the whole blocks of four pixels that the small picture is drawn in.
What a `Within` holds ends with the next sketch, here as for the painter.
The result is the same to the bit, which a test does with random scenes. What a program is told about its frames does not change.

**What is blurred is drawn small and kept.** A program that is seen through may ask for what lies behind it to be blurred, by
`ext-background-effect-v1` or by the older way of KDE. All that lies below the asked area is drawn once more at a quarter of the
size, blurred across and then down, and kept in a picture of its own. Only what the area covers is read, mirrored at its edges, so a window
that ends at the taskbar never shines into it. It is made anew only where something below it has changed,
so typing in a terminal over a blurred wallpaper costs nothing more. How far around such a change the screen is drawn anew follows
from what the passes read: the whole blocks of four pixels the change touches, as far to each side as the blur takes its texels
(two at a time, so always an even number of them) and two pixels more for the enlarging. What is asked for is blurred there and nowhere
else (`blurring.rs`): the rectangles of the region are laid out in rows, those that form a card with round corners, as most
programs tell theirs, are one card with a smooth edge, and any other shape is drawn piece by piece out of one blur. How far it spreads and
how much grain is strewn into it as it is enlarged are of the settings (`[glass]`), and hold for every program. Where it is turned off, all are told by
`capabilities`, so that they can turn solid. While a thing fades, it and its blur cross over with what lies behind as one picture (`share_while_it_fades`):
the blur is laid on only as strongly as leaves every pixel between what was there and what will be, so nothing is brighter or busier on the way than at both ends, and
what is closed keeps it for as long as its last picture is shown. A window that is captured alone, and its small picture in the overview, are shown without it: what lies behind
is not theirs to give away.

**Parts of VDE are of glass by one step** (`glazing.rs` of `vde-toolkit`), after all is placed and before it is drawn, so no program knows of it. The
lowest ground of a surface lets through as much as is wished, and is blurred behind, wherever it is and as it moves. What lies on it in a
shade of it becomes a thin veil of white, black or the accent that is told apart from the ground as before, and what is strong, such as a button in the
accent, stays solid. What reaches beyond the ground it lies on, such as a card that peeks out from behind another, is a ground of its own. A
shadow is drawn beside what is seen through and never under it, as it would darken its edge. The shares are worked out in light, as that is what the compositor mixes. On a picture, in high contrast and where nobody blurs,
all stays solid.

## The toolkit

Its look is vibeterm's, and its parts can be taken one by one.

- **`vde-widgets` turns state into shapes** and knows neither a window nor a GPU, so it is tested without either, and
  a program with a renderer of its own can draw them. vibeterm is such a program.
- **`vde-wayland` needs little of a compositor**: a surface, `xdg-shell`, a seat and the clipboard. Whatever else it
  speaks is `Welcome` in `Protocol::SPOKEN` and done without where it is absent. `vde-toolkit` also needs
  `linux-dmabuf`, as its pictures are drawn by the GPU.
- **An application is an `App`**: its state, `view`, which says what is shown, and `update`, which is told what was
  done. What it asks of the desktop goes through `Desk`. Another thread reaches it by a `Post`.
- **What opens from a panel is an element too.** A `Leaf` is a page of its own in a popup beside what raised it, and
  `told` names what the pointer rests on. Both, like menus, have a surface of their own and reach past the window. That
  surface hears fingers, input methods, drops, its own screen's scale and the pointer's shape just as the window does,
  follows what raised it when it moves and closes if that leaves sight. A popup grab or a copy names the press that
  caused it, shared across a window and its popups; a leaf raised without a press on a window asks for no grab, while
  one of a shell part still does so the compositor gives it the keys. What a window hears from another thread raises
  without a press, unless the application says it is the answer to one (`Desk::answer_a_press`), as the clash question
  and the drop menu of `vde-files` are, which wait for a disk on the way.
- **A tile of the dock may say which leaf shows its windows** (`Tile::peek`). It is shown where the pointer rests, with no grab and no
  keys, and glides to the next such tile. A click on a tile of several windows opens it with the keys instead. The application builds
  it of `Previews`, which only names each window and the place for it: `face/peeking.rs` keeps the times, and the popup tells the
  compositor where the windows are to be seen. `previews.rs` lays the cards out once for each answer of the application (`Arranged`) and knows where they were before. While they glide the popup
  keeps the larger of both sizes and the cards are drawn on their way in it, so the pictures of the compositor move in the same commit, and it is given the smaller size once they have come to rest.
- **`Element::editor` is text of many lines**, the whole of what is left of a window, or with `Element::lines` a field of a
  height. The application keeps a `Document` of `vde-document` and is told each `Action` to apply, and the element is handed
  only a snapshot. Where it is scrolled to stays with the toolkit, as that of a page does. Only the rows in sight are read
  and drawn, most in cells of one width, and the scrolling position is a row and the pixels into it, so that no row above it has
  to be wrapped or counted.
- **`Element::Grid` is a screen of letters in cells**, as a terminal has. The application hands over `Cells` of `vde-render`: rows behind an
  `Arc`, the cursor, and pictures with their places. A row that has not changed is the same `Arc`, and that is all the damage there is to
  tell: what was worked out for a row is kept by its pointer for as long as the `CellPlace` of the grid lives, which the application owns.
  A row reaches the painter as one text (see "A text is one stroke") with room for as many letters as the next 32 make whole, so that the rows after one that
  changed stay where they are in the memory of the card.
  Box, block, Braille and Powerline signs are drawn to the edges of their cells (`cells/signs.rs`), so that they meet whatever the font. A
  grid takes every key but the application's own shortcuts, with its release, and neither the press nor the release of such a
  shortcut, and says what happens in letters (`GridSaid`): how many fit, a
  key, a paste, the pointer, the wheel and the bar.
  `GridPen`s draw beneath and over its letters without making a row of its own anew, and `GridDown` moves the rows aside for something that lies over them, without a new size.
- **Tabs may lie at the side** (`App::has_its_tabs_at_the_side`). The application lays them out as areas whose key is `key_of_a_tab_at_the_side`, and the toolkit does with them what it does on the bar
  (`face/aside.rs`): they are turned to, carried up and down, pulled out, let go in another window and have the same menu.
- **`Element::Plane` is something larger than its place that the application draws itself**, such as the pages of a document. The application owns where it is and how large it is
  (`PlaneSpan`), and draws only what is in sight. The toolkit gives it both scrollbars, the keys and the pointer in pixels (`GridSaid`, as a grid has), and says through `PlaneMoved`
  how much is seen, where a bar was pulled to, and how far Ctrl and the wheel zoom at the pointer, glided as a wheel is.
- **What changes faster than it can be shown is read when a frame is due** (`App::catches_up`). The window asks only once the last frame was
  taken, so a flood costs no more than a look a frame, and a window nobody sees costs none.
- **A row of an editor that needs it is set as a whole** (`editor/set.rs`): one with letters of a joining script or one read
  from the right, an emoji made of several, or a direction mark (`stands_in_columns` of `vde-core` says which do not). Every other
  row, Latin with its marks, Greek, Cyrillic and Chinese among them, is written letter by letter into cells. A row that is set
  goes through `line_in_columns` of `vde-text`, so that letters join and go from right to left as in a field, and the cursor, a press, what is marked and the arrows go by the letters
  as they are seen. Plain letters are then put back into their columns, so that indentation stays in step with the rows beside;
  Arabic, Indic and other such letters keep their own widths, and an emoji takes the room of what is drawn. Where a row breaks
  is told by the widths of its words, each shaped once. A line begins at the right where its first letter is read from there,
  but never in a file of a programming language. Direction marks that override or set apart are shown as dots and change no
  order, so that no code reads otherwise than it is. `vde-clipboard` sets every row this way in the letters of the interface,
  with their own widths.
- **What was worked out for a row of an editor is kept by what is written in it** (`editor/kept.rs`), not by where it stands: its letters with
  their places, and where a line that needs setting breaks. A key so pays for the row it changes. A line of several KiB is wrapped in pieces that end
  between words, so that a letter typed near its start seldom moves the later ones. One of more than 8 KiB that is not wrapped is set in pieces
  too (`editor/long.rs`), cut where the letters on both sides go the way of the line, and only those in sight are. Their widths are
  known from then on, and a change sets the piece it is in again.
- **A heading of Markdown is measured in bold where it is set**, as `Colouring` of `vde-syntax` says which lines are headings, so that the cursor and where
  it breaks go by the bold letters.
- **A line of more than 16 KiB is coloured from the last place it stopped at** (`long.rs` of `vde-syntax`), in every language. Reading stops
  every 2 KiB and keeps what is open there. After a change it goes on from the stop before it until it meets one it knew with the
  same things open, and what is open at the end of the line goes on below. One drawing reads 256 KiB at most, and the next goes on.
  What runs on further than a stride (a comment, a string of one line, a word, the parentheses of Make) is a `Run` of `cursor.rs`, which
  stops at the stride and goes on from the next stop, so that the stops fall where they fell before a change. A loop of a language
  stops there too, and reads the beginning of a line only where it is not resumed. A part looks 1 KiB ahead, so past that the colours
  can differ from those of the line read at once: a key of YAML, TOML or INI, a target of Make, a number or a heading of TOML or INI
  longer than it may stay plain or take the whole rest, a here-document whose quoted end is longer is not seen, and a quote of INI or
  Make that no other closes within it is taken for a string where it begins a value and for a letter elsewhere. At most 32 things are
  held open, what a line of a shell has queued among them, and what is opened beyond that is not remembered.
- **A field goes by letters as they are seen**, grapheme clusters, and its cursor, a click and what is marked go by where each of
  them stands in the shaped line (`LetterSpan`, worked out once for a line), so that they land right in Arabic mixed with Latin and
  numbers. The arrows go to the side that is pressed. A long field of left-to-right text (over 512 bytes) is cut into pieces by the same
  rule as a long row of the editor (`long.rs` of `vde-widgets`), only the piece that changed is shaped again, and only the pieces in sight
  are drawn; a line with right-to-left text is still shaped whole. A `TextField` keeps the steps back of what was typed, a run of typing as
  one and a paste as another; a `SecretField` keeps none, as each would be a copy of the secret. What is marked in a field goes to the
  primary selection and the middle button pastes it, never where a password is typed.
- **A row of a list is chosen as a whole**, whatever in it is pressed, but for what does its own thing there (`Deed::Within`), such as a box to
  tick. A right press on that still opens the menu of the row.
- **A tree is a list** (`Element::Branch` in an `Element::Many`): the program says for each row how deep it lies, what holds it and whether it
  is unfolded, and keeps the order of the rows itself, so a large tree costs what a large list does. The toolkit works it by keys and tells
  screen readers of it as a tree.
- **A number that is typed or stepped** (`Element::spinner`) is held by the program as a number alone. The text being written stays with the
  toolkit until the field is left or the number is changed by something else.
- **A place that is pointed at by two shares** (`Element::Pad`), as the field and the hues of a `Mixer` are, says where its marker is and its
  words for it. The arrows walk the marker, and a screen reader is told it as a slider.
- **A drawing that only a pointer could work takes the same keys everywhere** (`Element::steered`): the arrows move, Shift with them resizes,
  Enter takes and Escape goes back once something is held. The program says in words what it holds, which is spoken as it changes, as the map
  of the screens in the settings does.
- **A row has a name, so that it is known again.** The rows of a card, the named groups of a page and what is told beside a sign are
  groups of the `Mover`: one that comes slides out from under the one before it, the ones below make room, the card grows with them,
  and what was chosen in one never flies to another. A row of a setting is named after it, everything else by its place.
- **`Face` is a window without the window.** Pointer, keys and text go in, shapes and wishes come out, and tests
  drive it so. `Window` alone speaks to the compositor.
- **An `App` that is like no element draws itself** in `draw_what_is_behind`, is told of pointer and keys by `hears` before
  anything else is done with them, and says by `card` where the compositor shall grow it from.
- **A part of the shell is an `App` too**, and says in `place` that it is a panel, a wallpaper, notices or an overlay. It is
  drawn without a frame. `run_on_every_screen` opens one on each, on those that come later too, and `Ready` keeps the GPU and the fonts for one
  that opens again and again.
- **The whole bar is one element** (`Element::Dock`). `page/docked.rs` alone knows its measures, which all follow from its
  thickness, so that every icon has as much room on each side and the corners inside follow those outside. It is laid out along
  one line, across or upright, and every target reaches over the bar's whole thickness. Tiles are known by a key and halves by the leaf they
  open: `Mover` lets the others slide when one comes or goes, and the tile of the active window unfold (`Moving::Unfolding`), with nothing laid out
  for it. Each tile has a ground of its own, which fades; none glides to the next.
- **A panel says that it floats or hides, and the compositor does it.** Only the compositor knows when a window touches the
  panel. It tells one that floats, which then glides to the edge in 200 ms and back, and it slides one that hides off the
  screen itself, with nothing drawn by the panel. `Desk::stays` keeps a panel that hides in sight while a window asks for
  attention, and what opened from it does so too. One that hides comes for what is dragged to its edge, though not for a
  button that is only held there. The room around a floating panel belongs to it, so that a press at the very
  edge of the screen still finds its button. One that floats and is not to make way for windows says how much more it keeps
  clear (`clear`), so that a maximized window ends above it with the same room as below.
- **A window that stops filling the screen is shown as it was until it has drawn itself smaller**, for a second at most
  (`as_it_is_shown`). A game leaves the full screen as the first thing it does when it ends, and draws nothing more: it goes from where it was
  seen, not by way of a place it never took.
- **A panel that is made thicker, floats or hides stays the panel it was.** It tells the compositor so while it is shown, and only another
  edge or screen opens it anew. A window grows into the place of one that goes at once, and gives it back once the panel lies there
  (`comes_back`), so that no wallpaper shows between them. Such a window is never stretched: its picture is that of its size.
- **A menu that is opened within a leaf lies on that leaf** and is drawn into its picture, so that nothing new is asked of the compositor and what it was
  opened from stays in sight. Escape or a press beside it closes the menu alone, a press beside the leaf both. One that is larger than the leaf takes its
  place instead. Letters typed into a leaf go to its search field again, whatever was pressed in it before.
- **A leaf whose height changes glides within a popup that is as high as the higher of both** (`height_while_it_glides` of `raised.rs`). It grows before anything is
  drawn and shrinks once its card has arrived, or after half a second where something in it never rests. The card and what lies in it are held to
  the side by the panel (`holds_to`), so a popup that only moves takes them along. A picture is shown with the serial it was drawn for, never with
  a later one, as the popup would be at its new place with its old picture.
- **A leaf that stretches has its largest size while it is dragged** (`App::stretches`). The popup is asked to grow once, only the card in it follows
  the hand, held to the panel, and the popup shrinks to it when it is let go of. So the popup never moves below the pointer that pulls it.
- **What is dragged to another width is the toolkit's until it is let go of.** The side of a `Frame` and the columns of
  a table follow the pointer with nothing asked of the program, which is told the width once. A list that is zoomed or
  laid out anew keeps under the pointer what was there.
- **A large folder is never sorted on the thread that draws.** It is ordered by the thread that reads it, or by one of its
  own when the order is changed, and the old order is shown until the new one is there. What is chosen is kept as
  stretches, so that all of a large folder costs no more than one file. How files are shown is written by another thread
  once it has stopped changing, and a folder sorted on its own is kept in the state folder.
- **Settings are a `Book`** for a program that wants no page of its own: sections and fields as data. The page, its search and
  its keyboard come from `Panel`, as does what a screen reader hears of it (`Panel::told`) and may press (`Panel::reaches`), since a panel is drawn
  past the walk that notes elements.
- **A dialog is a window of its own** (`face/apart.rs`, `window/apart.rs`): what `App::dialog` says, About, a question (`Desk::ask`) and a leaf that is raised
  beside nothing. The program knows nothing of it. One `Face` holds both windows, and one thread, connection and `Renderer` serve them: the window of the dialog takes the place of the wire, the stage and the
  extent in front, so that menus, leaves, fields and clipboards work on it as on any window, and what belongs to the window lies in `Behind` until the dialog is gone. What is
  told to the window behind is heard by turning both around (`turned_around`). Keys go to the dialog wherever the focus is, and the pointer does nothing behind it, so that it works on desktops without `xdg_dialog_v1` too. What is no window, such as the lock, draws its dialog within itself.
- **A dialog tells its height itself.** `Dialog::tall` is 0 wherever what it holds can tell, which is the rule. What it wants is measured with each
  drawing and bounded by what the compositor allows, and `Growth` lets the window follow by a spring while the page is laid out at its final height from the start.
- **Tabs of programs fold** (`chrome/folded.rs` of `vde-widgets`). Where each one goes is laid out at once and clicks are read against that; `Mover` lets
  the edges follow, and `Moving::Unfolding` is a ground as wide as its tab is by now. What has to be known from one layout to the next, how
  far the bar is scrolled and which widths are kept after a close, is in `Folds`. `App::sign_of_tab` gives the picture of a file or folder.
- **A program adds to the menu of a tab with `App::menu_of_tab`** and to that of the "+" with `App::menu_of_new_tab`, both empty unless it says otherwise.
  What they give stands in groups of its own before what the toolkit offers (moving to another window). The "+" has a menu only where a program gives one, by
  a right click, and a left click still opens a tab at once. Such a "+" is also reached by Tab, opens by Enter and offers its menu by the Menu key or
  Shift+F10, as the tab in front does, and screen readers are told of both menus. The menus are asked for when the title bar is laid out and heard, so they are
  cheap to make. A chosen entry can come back after its tab has gone, so it names what it acts on and is checked when it arrives.
- **The picture of a carried tab is drawn again while it changes** (`Growing` in `card.rs`), into a buffer of its own each time, on the surface the drag
  began with. The data source is told whether a bar would take the tab, and that decides whether it goes toward a window or a tab.
- **A program puts its own buttons in the title bar** with `App::title_buttons`, before the window buttons. Tabs make way
  for them, and a press on one never moves the window.
- **A program says what it is** with `App::about`. A click on its icon then offers its settings and About, which is a
  dialog of the toolkit, the same in every program. What the computer is (`machine`) is told by the About page of `vde-settings`
  alone.
- **No program has a palette of commands.** What `App::commands` lists is done by its keys, and what a program can do is in its menus. Only a program that is itself a list, such as the launcher, shows them.
- **A program has settings of its own** in its window (`OwnSettings`, Ctrl+, or a click on its icon), a tab after all others that stays until it is closed: the rows of `sheet`, as in
  `vde-settings`, and with them its font and the size of its text. They are kept under `[programs.<its name>]`, and what is
  not said there is as the desktop has it (`Settings::text_of`). Changes are shown at once and written by a thread.
- **A card may float over the text** (`Element::Floating`). The text stays where it is, and only what is found or typed
  is scrolled out from under the card, past the top of the file if need be.
- **`vde-settings` draws its own pages** out of `Frame`, `Rows` and `Setting`. A row is made by a lens, a function to the one
  thing in the settings it changes: from it come what it shows, what it does and whether it can be put back. A page is made
  anew each time, so the search is all pages made and their rows sorted out.
- **The first start is `vde-settings --first-start`**: a card over the desktop that wraps the same `SettingsApp`, so each
  choice is worn and written as on its page. The taskbar begins it once, for a person with neither a settings file nor
  the mark `vde/first-start` in the state folder (`FirstStart`), and the About page begins it again. Every question has an
  answer from the start, one can be opened at a time, and only the network opens by itself, where a computer with an antenna is not connected.
  Starting leaves one notification with the keys worth knowing.
- **Light or dark is said by the application, else by the desktop over its settings portal, else by VDE's settings
  file.** In VDE the file alone counts. Less motion is asked of the portal too. `org.freedesktop.appearance` defines
  `color-scheme`, `accent-color`, `contrast`, `reduced-motion` and `button-placement`, and has no words for room between
  letters or lines or for a heavier focus ring, so `vde-portal` adds none of its own.
- **Room between letters and lines holds for interface text alone, never for a fixed grid** (`Writing` in `vde-text`).
  Terminal grids and editor columns align by fixed cell widths and row heights, so `Family::Fixed` keeps its natural
  spacing and metrics; interface text turns off optional ligatures where room is added, keeps combining marks and emoji
  sequences whole, and never pulls joined scripts (Arabic, Syriac and the like) apart. Changing either setting increments
  `Fonts::written_anew`, which clears `Widths`, `KeptLines` and `Fonts`'s own caches at once.
- **A screen reader is told what was drawn.** While `org.a11y.Status` says that somebody listens, the walk that draws a page also notes
  what it draws, and `face/heard.rs` makes a tree of that and of the title bar, menus, dialogs, questions and the palette. A program writes
  nothing for it: words come from what it shows and from its hints, `Element::called` names a drawing, `spoken` says words when they change,
  `hushed` keeps words back, `linked_to` gives a link its address (`org.a11y.atspi.Hyperlink`), `with_cells` lets a virtual table answer for
  rows that are not drawn without building them (`TableCells`), and an `App` that paints itself lists what it painted in `voiced`. The rows of
  a side bar of a `Frame` are told as lists, one for each run below a heading and named by it, each entry with its place among them
  (`Hearing::gathers_into_lists`), inside a `navigation` landmark while the body sits in a `main` landmark, search fields in a `search`
  landmark and `Tools` in a `tool bar`. Headings carry their `level`, lists carry `posinset` and `setsize` (without `MANAGES_DESCENDANTS`),
  tables expose `org.a11y.atspi.Table` and `org.a11y.atspi.TableCell` with total rows, columns, column headers, selection and unfolding,
  asking for an undrawn cell returns a virtual cell object answered from the snapshot and `ScrollTo` scrolls the table to it; controls are tied
  to their labels, descriptions and `Tone::Danger` errors by `LabelledBy`, `DescribedBy` and `ErrorMessage` (with reciprocal relations and
  `State::InvalidEntry`); containers expose `org.a11y.atspi.Collection` with bounded match rules for structural navigation; live notices carry
  `live`/`container-live` and speak politely, field errors and danger prose urgently (never danger figures, keys, headings or table cells),
  progress bars emit throttled `accessible-value` changes at most once a second and at their end without duplicate announcements, nothing
  twice, and a password field never reveals its text or length. Interfaces and queries are checked against `at-spi2-core` 2.63.0 (`5ff8847`)
  and Orca 52.alpha (`7231a74`). `vde-aloud` keeps the last tree on a thread of its own, answers from it and sends only what differs, so the drawing
  thread never waits for the bus. With nobody listening nothing is noted, built or sent, and a frame costs one look at a flag. It speaks
  AT-SPI2 with `zbus` itself: AccessKit wants a second `zbus`.
- **Every window is checked in the tests without a GPU, a compositor or a network** (`Offscreen::check` and `Offscreen::check_with` in
  `vde-toolkit/src/offscreen/check.rs`). One call walks the screen reader tree and the drawn shapes (`Shape`, `Target`) of the page and returns
  a typed `Checked` holding every `Finding` (its `FindingKind`, words, logical bounds, theme and text size): interactive controls without a name
  or with a non-interactive role, enabled controls unreached by `Tab`/`Shift+Tab` (folding `walks_by_keys` into the same walk), focused stops
  whose focus is not seen in the drawn shapes, focus trapped in a cycle while other stops remain unvisited, focus lost when a modal dialog
  closes (`Face` saves and restores `focused_behind`), text contrast against what really lies behind it in the shapes (compositing fills, moving
  surfaces and radial wedges under active clips) against what `Wear` promises in all four shipped themes (Dark, Light, Dark High Contrast, Light
  High Contrast; disabled controls and `wear.off` text are exempt), interactive targets smaller than 24×24 logical pixels unless exempted by
  WCAG 2.2 (2.5.8) spacing or inline links (`target_meets_size`), text newly cut off with `…` at twice text size with no hover hint or
  description telling it whole, and bare danger/warning/success indicators drawn without a nearby sign or word. A new page or program joins by
  building its `Offscreen` with its existing test stand-ins and calling `window.check().assert_clean()` (or `window.check_with(&exceptions)`
  with typed `Exception { kind, words, reason }` values when an exception is genuinely needed, never a silent filter). What it cannot see:
  contrast of text drawn over a `Shape::Picture` or video frame (counted in `Checked::unknown_behind`), colour-only cues expressed inside
  rendered bitmaps or natural-language wording, and surfaces outside `vde-toolkit` such as the compositor's own overlays or external programs.
- **A line a screen reader is told is a row as it is seen.** An editor notes the rows in sight with the place of each letter, a field its one row
  (`SeenRow`). Any other row is cut from the text when it is asked for, by columns of one width, and never past a row in sight, so that a text read
  from end to end is told once. Offsets are counted in letters, which each node of the rope counts once and keeps, and only when asked.
- **What the compositor draws itself, it tells itself.** The bar above a window that draws none, with its buttons, the windows that are
  switched between and all windows seen from above are each a window of their own over `vde-aloud`, there for as long as they are seen
  and never while the session is locked (`shell/voiced.rs`, sent by `speaking.rs`). A button pressed there does what a click does. While
  nothing listens, a turn of the compositor costs one look at a flag.
- **A screen reader is begun and hears the keys only where the person turned it on** (`screen-reader` under `[ease]`, Super+Alt+S).
  `vde-portal` then starts Orca and offers `org.freedesktop.a11y.KeyboardMonitor`, as KWin and Mutter do (`reading.rs`). It asks
  the compositor for what Orca wants of the keyboard over `vde_reader_v1`, which only a part of the shell can have, and the compositor
  (`shell/reader.rs`) settles for each key whether it may be told at all. Super+Alt+S is never kept from the desktop and drops every
  grab, so a screen reader that hangs holds no keyboard.
- **Where the pointer is goes to that screen reader alone, and only as it asks.** `vde-portal` offers
  `org.freedesktop.a11y.PointerLocator` beside the keys and admits the same process. The compositor answers with the process of the program
  under the pointer and the place in its window, and says once, at the next move, that the pointer moved: a reader that stops asking is told
  nothing more, and while none has asked a move costs one look. While the session is locked or asleep, a question is asked or a secret is
  typed, nothing is told (`AccessDenied`, which `libatspi` takes for a locator that is there).
- **One colour marks what is chosen**, and `Settings::theme` alone says which. A ready one has a shade for dark and one for
  light, one's own is moved towards the text until it can be seen, and danger and warning go out of its way. That of the
  wallpaper is found by `vde-wallpaper`, which has the picture open anyway, and written beside it for all the others.
- **Changed settings are taken up at once.** Every program and the compositor watch the file and are told of it in
  `settled`. It is edited, not written anew, so what the person wrote beside the settings stays, and every change is made
  under a lock beside the file so two programs never overwrite each other.

## Text

**Nothing a key does grows with the file.** The text of `vde-document` is a tree of small pieces that never change, so a change
makes only the few pieces on the way anew and shares the rest: a snapshot costs one count, a step of undo is the text as it
was, and a file is unchanged when its tree is the one that was saved. Each branch knows its bytes, its line breaks and how
wide its lines are with tabs of 2, 4 and 8, so that a line and a column are found in a line of a million letters as quickly
as in any other, and the width of tabs is changed at once. Where long lines are wrapped, a line is cut into pieces of 4 KiB,
and only the pieces looked at are wrapped.

**Only what is seen is coloured.** `vde-syntax` reads a text line by line: from how a line begins, such as inside a comment
or a script of a page, and the line itself it tells what is what and how the next one begins. It keeps how every 256th line
begins, and after a change forgets only what comes after it, which it finds by comparing the two trees. A jump far past what
is known is shown plain while another thread catches up. A line of more than 16 KiB is read in parts. The language is that of the
name or the first line, unless one was chosen for the file, which is remembered in `$XDG_STATE_HOME/vde/languages`, the
oldest of 500 forgotten first. The colours are made of the ready accents, for dark and for light (`CodeColours` in
`vde-theme`), and each is read on the ground.

**`vde-editor` never waits for a disk or a search while drawing.** Files are read, saved, looked at again and chosen on other
threads, and what is sought is sought on one of its own, which gives up on a search once another is asked for. A file is
saved by writing beside it and renaming, with its rights and attributes, or written over where a rename would take it
from its owner or from its other names; what somebody else changed meanwhile is never written over unasked. The ten
texts opened last are kept in `$XDG_STATE_HOME/vde/recent-texts`, for the person alone to read, and another thread looks
up which are still there, their icons and their dates for the start screen and "Open recent".

**What changed since a file was saved is marked beside its lines, and no key waits for it.** `Former` of `vde-document`
compares the text as it was saved with the text as it is, line by line: what the two trees share is skipped, so that a few
changes in 190 MB are found at once. A thread of `vde-editor` does it (`marks.rs`) and gives up on a comparison once another
is asked for. Until it is done, the marks found before move along with the lines (`Notes`, `Moved`), and if they were right,
no other frame is drawn. The same comparison with the file of another app puts the lines it wrote below the ones it
changed (`Between`): they are rows of the page and are scrolled with it, and no place in the text.

**`vde-faces` knows every installed font without a window.** It shares fontconfig discovery with `vde-text`, reads font
tables with `skrifa` and `read-fonts`, classifies kinds from PANOSE, `OS/2.sFamilyClass` and `post.isFixedPitch` (with a
small named table as last resort and `Other` where nothing says it), detects scripts against in-use letter sets, lists
variable axes (including hidden ones), named styles and user-selectable OpenType features, resolves Unicode letter names
and blocks (`unicode_names2`, `unicode-blocks`), and finds duplicate font files sharing a PostScript name across folders
(`Library::duplicates`, marking the copy fontconfig selects first as in use while ignoring faces inside one collection
file). Results are kept in a versioned snapshot validated as untrusted input, targeting under 5 ms for text coverage
across 500 families. Untrusted font files and ZIP archives are inspected inside a confined `vde-apart` process
(`vde-packing` for ZIPs) with bounded sizes and overlapping-table rejection; user installs write atomically into
`$XDG_DATA_HOME/fonts/<family>/` with per-file outcomes, trash replaced or removed user files via `vde-work::Bin`, and
turning fonts off writes `$XDG_CONFIG_HOME/fontconfig/conf.d/90-vde-disabled.conf` with `<selectfont><rejectfont>`
(which `vde-text` also heeds while keeping a fallback so VDE is never left without letters, and `vde-faces` tells our own
rule apart from another's via `Off::ByUs` and `Off::ByOtherRule`).

**`vde-fonts` is the window over `vde-faces`.** It calls `vde_faces::reads_apart()` first in `main` so font and ZIP
inspection runs confined, loads the library from another thread while the window is already up, and virtualizes both the
font list and the letter grid via `Element::Many` so only visible lines are built and shaped. A collapsible sidebar
filters by collection (all, installed by you, turned off, duplicates), kind (each shown with "Aa" in an installed font of
that kind), language, variable flag, and OpenType features. One font can be pinned above the scrolling list, and
clicking a line opens a raised card in place with Styles (live variable axes and upright/italic styles), Letters
(searchable grid with hover hint and click-to-copy), Features (before-and-after previews with live switches), and
Details. Fonts lacking letters in the sample appear beneath the rest with missing letters drawn as warning boxes.
Variable axes and OpenType features reach `vde-text` through `Shape::Sample` and `Voice::axes` (`harfrust` shaping and
`swash` rasterization with bounded axis and line caches). Its own state (typed words, size, opened font, tab and pinned
font) is kept in `$XDG_STATE_HOME/vde/fonts`, and its own font and text-size overrides use `OwnSettings`. User fonts
move straight to the trash with an inline Undo bar (`vde-work::Bin::put_back`); system-wide installation ("Everyone")
and removal of fonts installed under `/usr/local/share/fonts` confirm first and go through `vde-helper fonts`.

## The terminal

`vde-vt`, `vde-vt-pictures` and `vde-pty` come from vibeterm, with its tests, recorded sessions and fuzz targets (`fuzz/`).

- **What a program writes is read and understood on a thread of its own** (`shell.rs`). Under a flood that thread only reads, and a second one
  understands (`flood.rs`). Neither ever waits for the window: the lock on the `Terminal` is given up after each piece of at most 32 KiB.
- **A key is written by the window's thread in the same turn it came in.** It asks the `Terminal` for the modes and nothing else.
- **The window is woken once for all that came since it last looked** (`awaits_a_look`), and looks when a frame is due. `View` of `vde-vt` says
  which rows changed since then, and only those become new `CellRow`s (`cells.rs`), which is where colours are settled: inverse, dim,
  chosen, and a letter that could not be read on the ground of the selection.
- **The person's own shell is started before the window is there** (`early.rs`), in the size it had last, while the card is still being opened. So is
  that of every pane of a window that comes back, as far as it will be seen; one in a tab behind, or hidden by one that fills the tab, waits until it is
  turned to. A command asked for with `-e` waits for its real size, as it may ask for it only once.
- **A screen a program is in the middle of writing is not shown** until it says that it is done, or 150 ms are over. The reading thread keeps
  that time by how long it waits for more, so no timer runs.
- **Nothing runs while nothing happens.** The cursor blinks only where the settings ask for it (`blinking.rs`), and stays lit for good after 10 s without a
  change, so that nothing is woken by it any more. `App::catches_up_at` says when the next turn is due.
- **The wheel glides and a flick coasts by the toolkit**, along the same curve as on every page, and arrive as smooth steps. Where a program counts
  the steps of the wheel, or on the second screen, a notch stays one step (`Grid::glides`).
- **A `Pane` is one program in one grid** and knows nothing of tabs. `Terminals` holds panes by the `PaneId` that `Tab` of `vde-widgets` has. What a shell has to say goes through `News`.
- **Several panes in a tab are nested `Element::Halves`** (`paned.rs`), shaped as the `Split` of the tab. Each grid is drawn and changed for itself, and
  one that is not shown is neither looked at nor set. Among several grids the one that `takes_the_keys` has them: the toolkit says `GridSaid::Entered` where a
  person turns to another, and the application decides. A pane that is pulled by its bar is told of by `Stroke`, and the grid below it by `GridSaid::Crossed`.
- **Typing into all panes leaves out one that hides what is typed**, and where that is the one in use, it alone hears the keys. So a password goes to one.
- **Windows come back at the next start** (`keeper.rs`) where that is switched on. Their tabs, panes and folders lie in `$XDG_STATE_HOME/vde/terminal-windows`,
  the last 2000 lines of each pane in `$XDG_RUNTIME_DIR/vde-terminal`, which is memory: what programs wrote never reaches the disk and is gone once the
  person logs out. Both are for the person alone. Commands are never kept, nor is a pane that was opened for one. A thread of its own writes 5 s after
  something was written and sleeps otherwise, and a window that is closed writes at once. Windows closed within 10 s of each other come back together.
  One that is started for a folder or a command leaves what is kept waiting for the next start that asks for nothing.
- **What a program wants to be noticed is a mark of its pane, shown on the tab** (`app/watching.rs`): its bell, its progress and the end of a command of 10 s and more
  that nobody saw. A pane that is hidden or not in use keeps its mark until it is used. Notifications and the progress on the taskbar go through `Outside`, which tests put themselves in the place of. One thread
  for all windows talks to the service (`Notifier` of `vde-status`), a later notification of the same name takes the place of the first, and what is
  answered goes to the `Shell`, which knows the window its tab is in by now.
- **A tab says which computer it is on** (`elsewhere.rs`). It is read from the arguments of the program that leads elsewhere and is typed into: ssh, sftp,
  mosh-client, et, telnet, docker, podman, lxc, incus, kubectl, machinectl. An option that is not in the table of its program names nothing, as its value
  could be taken for the computer. The name is shown without user and port, cut to 64 letters, and keeps only letters, digits and `._-:%+/`. The thread
  that reads the program looks, as output arrives: when the program in front is another, or 500 ms have passed, and never on a timer. The `Shell` holds the
  name and the last title, so a tab that moves to another window says it there too. The name stands before the title, alone where the title says no more
  than the program, and not at all where the title names it. It is part of the text of the tab, not the chip of `vde-widgets`, which the toolkit does
  not draw.
- **The menu of a tab on another computer offers a new tab and a new window on it**, and that of the "+" a new tab on each computer the panes of the window are
  on, five at most, each name once. Splits are left to the menu of the pane, where what is split is seen. The entry holds the pane and the name, and where that
  pane is gone or no longer reaches that name when it is chosen, it opens here and says so, never elsewhere.
- **Going there again is asked for, and for `ssh` only** (`again.rs`). "New tab" opens here. "New tab on …", and the same for a window and a split, start
  `ssh` again with the destination, port, user, jump host, identity, config file and the few settings of that kind it was started with. A remote command,
  forwardings, `-N`, `-f`, `-M`, `-S` and connection sharing are left out, and an option that is not known refuses, so that it opens here and says so.
  The arguments go as a list, never through a shell. It is only done where the file the running process was started from is the `ssh` on the path. Such
  a pane is a command, so no window that comes back connects by itself.
- **It starts in the folder the running `ssh` was started in** (`/proc/<pid>/cwd`), as `-i`, `-F` and `IdentityFile` may be said from there. Where that
  folder is gone and such a path was kept, it opens here.
- **A pane that was gone there with outlives a failed connection.** `Start::reaches` holds the name of the computer, is handed to a new window by `said()`, and
  the `Shell` keeps the whole `Start`. Only such a pane stays when its `ssh` ends with 255 or by a signal: its grid is read, scrolled, selected and copied,
  a sentence stands below it, Enter starts the same command in the same pane and Ctrl+D closes it. Whatever else is typed or pasted is dropped, and nothing
  is written to the ended session. Any other code is the far shell's own `exit`, and closes it. A `-e ssh …` is not marked, whatever it ends with.
- **A tab that moves to another window takes its `Shell` along.** The shell is told whom to speak to from then on, and the new window makes a
  view of its own, so nothing is stopped or lost.
- **Started from the desktop, all windows are one process**; from another terminal it is a process of its own, as the editor is. What is asked of
  the one that runs (`asked.rs`) is the folder, the command and the surroundings of who asks, each byte written in hexadecimal, so that any name of a file arrives.
- **The one that runs is asked from outside** over a second socket in the runtime folder (`asking.rs`), which only the same person can open and which
  checks who it is. An `Errand` goes to all windows, and the one that has the tab answers. Who asked is an open socket that is kept with the
  shell until its program is done (`waiting.rs`), so nothing waits on a thread. Programs in the terminal itself may not type into its tabs, and
  nobody may where a password is asked for.
- **Settings of vibeterm are read once** (`before.rs`), if nothing was set for the terminal yet. That it was done is kept in the state folder.
- **The colours are the desktop's** unless a scheme is chosen (`schemes.rs`): ground, text and cursor of the theme, and sixteen colours to match.
- **Several lines are not pasted unasked** where the program would run each as it comes, nor is a text with letters that cannot be seen.
- **A search runs on a thread of its own** (`searching.rs`), which takes the lock for one piece of the lines at a time and gives up once something else is
  sought. What is written while the strip is open is searched at most every 200 ms, and the match shown stays the one it was (`renew_matches`).
- **What can be opened is found by `vde-vt` and looked up elsewhere** (`things.rs`): whether a path is there is asked on another thread, and only a link that
  leads somewhere is underlined. Nothing opens without Ctrl and a click, the menu or its letters. A scheme that is not one of the web, and `ssh`, are asked about.
- **A file goes to the app that usually opens it** (`opening.rs`), and to an editor with its line, each told in its own way; `vde-editor` takes `+LINE:COLUMN`
  before a file. What may run is never started: its folder is shown instead.
- **The letters over links are written over the grid** (`view/drawn.rs`) in its own cells, and the text steps back meanwhile. While they are shown, keys go to them and not to the program; with Shift the
  letter copies instead of opening.
- **What is told beside the text never changes how many rows the program has.** The search, and the command whose output fills the window, are rows that lie over the grid (`view/above.rs`). `GridDown` says how
  tall such a row is and how many rows at the foot are empty: the text gives way only as far as that, and what is half covered then is not drawn. Going to a match, a prompt or a page reckons with what is covered.
- **How a command ended stands at the end of its line** (`view/drawn.rs`), from the marks of the shell: where it failed or took 2 s, and never where it was stopped with Ctrl+C or by a closed pipe. It
  is drawn by a `GridPen` and is no part of the text, so it is neither copied nor found, and gives way where letters stand. The same pens mark the output a menu is about and where matches lie beside the bar.
- **The bar of a pane is there only while the pointer is in its first row** (`app/panes.rs`) or while it is pulled. Panes that are not in use step back, by as much on a light ground as on a dark one: the card
  blends in linear light, so the share is worked out from the letters and the ground (`Tones::step_back`).
- **The name of a tab is the folder at a prompt, the program while one runs, and the computer where it is another one** (`app/there.rs`). Tabs stand on the bar, or at the side if the settings say so (`view/aside.rs`), in
  groups by computer, each with its progress, for how long it has run and whether it asks for something. The clock beside a name wakes the window once a second, and only where tabs are at the side and one of them works.
- **Prompts are known by the marks of the shell** (`vde-pty/shells`). By them prompts are gone to, and the output of a command is selected and copied.
- **Shortcuts of the terminal come from one list** (`keybinds.rs`) that holds each file name, group, label, command and usual chord together, and is shown under Keyboard shortcuts in the terminal's own settings. Keys without a modifier (save F-keys and usual non-letter chords), Ctrl with a letter alone, and keys held by the desktop are refused; a chord another terminal command holds asks before taking it over.
- **Files go to another computer over the ssh that leads there** (`transfer.rs`, `remote.rs`, `app/carrying.rs`): by `scp`, with what `again.rs` lets an `ssh` be done again with, and refused where
  that refuses. It runs in a tab behind, whose sign shows how far it is, comes to the front only to ask for a password, goes once it is done, and stays like a lost connection where it
  failed. Nothing in Downloads is replaced.
- **A screen reader is told the lines in sight** (`Grid::aloud`), as a role of its own with the place of each letter. The text is put together only while somebody listens,
  and at most every 60 ms. Lines have lasting numbers (`Pages::first_line`), so that a screen which scrolls by one says one line and not all of them.

## Input

- **`vde-input` reads the devices itself**, without libinput. `Device` turns what the kernel says into `Input`, once for each
  report, and the compositor alone decides what it means.
- **What natural scrolling turns round says so.** `vde-input` turns it round and hands that on with it, and programs hear it by
  `axis_relative_direction` of `wl_seat` 9, so that a slider can still go the way the hand does.
- **A lock is as good as the keys** (`pointers.rs`). Whoever is typed into and asks to lock the pointer has it, from another screen and from below a card that lies over it too, and it comes to the
  middle of the window if it was not in it. Without the keys the lock rests, be it for a menu, all windows from above or another window, and the pointer is an arrow over a program that hides it.
  Nothing is remembered: a game that let go of its lock meanwhile leaves the pointer alone. What is heard of the hand is sent to programs at once and not after the frame that may be drawn in the same turn.
- **A mouse goes as far as the hand** unless the settings ask for one that goes farther with haste. A program that
  asks for relative movement is told both, so a game reads the hand and not the curve. Programs outside a sandbox may
  also steer the pointer over `wlr-virtual-pointer-v1` while the session is unlocked, and buttons they held are let go
  of if they leave.
- **Keys that stick, wait or rest are settled before anything hears them** (`Steady`, of `[ease]`), so that shortcuts, programs and the
  lock hear the same. A key held to move the pointer or a window counts as used and does not stick after. Which ones stick is told to the panel
  (`vde_stuck_keys_v1`) only as it changes, and stands before the other icons for as long as one does.
- **A `Touchpad` is a state of fingers, in millimetres.** What they do is decided once they moved far enough and kept
  until their number changes: one moves, two scroll or pinch, three or more swipe. A hand that types or lies on the edge
  is not heard. It holds no clock: `due` says when it wants to be asked again. Fingers that came and stay where they are for 40 ms rest, which is told as a
  hold, so that a page that coasts stops. One that is left behind after scrolling does not rest.
- **Three fingers belong to the program below the pointer**, over `pointer-gestures-v1`. Four belong to the desktop: up shows all windows,
  and to the side goes through the desktops, or through the windows where there is only one desktop.
- **A finger on a screen is a finger** to a program that knows them, and the pointer to one that does not. One
  that moves a window or drags something is taken from its program and steers the pointer, so that there is one way
  to move and to drag. The pointer is not shown meanwhile.
- **A drawing tablet is told by what it can do**, never by its name: one with a pen, with or without a screen under
  it, and its pad. `Pen` is all there is to know of a tool after one report of the kernel, with the kernel's time, and
  the compositor tells the program what changed, in one frame for each report. Nothing is smoothed, held back or put
  together, and what was heard of a pen is sent before anything is drawn. The mode of a pad is the lamp that the
  kernel's driver has lit for it, below the input device itself. Where it has lamps on both sides, each side is a group of its own with half
  of the buttons, and the kernel counts the left side last.
- **The pen is the pointer where it has to be.** A program that speaks `tablet-v2` hears the pen on its own picture and
  no pointer beside it. Everywhere else, on title bars, the parts of the shell and programs that know no tablets, the
  pen moves and clicks as the pointer, its button as the right one. While the tip is down it stays with whom it began
  with, and a window that is moved or something that is dragged takes it, as it takes a finger. There is one pointer on
  the screen: it is where the pen or the mouse was moved last, with the look its program gave that one.
- **A pen display is its own screen**: the built-in one where the pen is built in, else the one that is alone in having
  its size, else as a touchscreen. A tablet without a screen is stretched over all of them. A pad follows the keys.
- **Tablets and touchscreens have settings by their name** (`[tablets]`, `[touchscreens]`): the screen they belong to, and of a tablet the part that is
  used, its aspect ratio, how hard its pen presses before it counts, how pressure grows, and what its buttons send. How a pen presses is settled
  in `Stylus` of its own device and where it points in the shell, so a mouse and a keyboard pay nothing for it. A screen that is not there counts as
  none chosen. The settings find what is plugged in by `plugged_in` of `vde-input`, from `/sys/class/input`, as only the session may open the devices, and show nothing of what is not.
- **Mice keep their DPI and report rate by stable identity** (`[mice]` in `vde-config`, keyed by HID++ unit id, serial, or `vendor:product`). Settings and `vde-portal` speak to them only through
  `vde-helper mice` (`vde-mice`), never opening `hidraw` in the session. Settings (`pages/pointing/mice.rs`) lists mice when the page comes into sight and when `hidraw` uevents
  arrive (`vde-status`'s `Uevents`), never on a clock; every errand runs off the drawing thread. Mice whose `DpiStorage::takes_changes()` holds (`Host` and `DeviceMemoryOnly`) are
  changeable while `OnboardMemory` offers switching to host control. For `Host`, slider drags write live and coalesce to at most one queued latest value while a write is in flight;
  for `DeviceMemoryOnly`, the slider sets `Number::is_said_at_the_end` so a drag writes at most once on release and never writes a value the mouse already holds. Step controls are
  bounded by `max_steps` and hidden when `max_steps == 1` (writing only `SetDpi`, never `SetSteps`). Where `current_known` is false, Settings shows its kept value from `[mice]` or a
  dash with a muted slider and no chosen step until the person picks one, and labels `Unconfirmed` writes as set rather than read back. Settings are written only after the helper
  answers, and troubles (including retryable `Busy`) or onboard-memory control are shown inline on that mouse's card with the value the mouse really holds.

## Gamepads

`vde-pads` knows gamepads without a window, without `unsafe` and without a daemon in the input path.

- **Discovery, grouping and battery come from sysfs and netlink, without polling.** `discover` scans `/sys/class/input/event*` (bounded so thousands of hostile entries cannot grow without bound) and tells gamepads apart from keyboards, mice, drawing tablets, touchscreens, accelerometers and touchpads. Motion sensors (`INPUT_PROP_ACCELEROMETER`, as created by `drivers/hid/hid-playstation.c` and `drivers/hid/hid-nintendo.c`) and controller touchpads (`INPUT_PROP_BUTTONPAD` / `ABS_MT_POSITION_X`) sharing the same parent device or physical path are attached as companions to their gamepad rather than listed on their own. Batteries and charging state come from `/sys/class/power_supply` tied by sysfs device tree or matching Bluetooth address (`ps-controller-battery-*`, `nintendo_switch_controller_battery_*`). A node that cannot be opened is still listed with its `Access` reason. Hotplug listens on `KOBJECT_UEVENT` (udev group first so `70-uaccess.rules` permissions are already set, falling back to kernel uevents) for `input` and `power_supply` changes.
- **Kind and positional buttons keep the kernel driver in view.** Gamepads are classified into `Xbox`, `PlayStation`, `Nintendo` and `Other` by real vendor and product numbers from `drivers/input/joystick/xpad.c`, `drivers/hid/hid-ids.h`, `drivers/hid/hid-playstation.c` and `drivers/hid/hid-nintendo.c`, with the bound driver as fallback. Buttons are always named by physical place (`south`, `east`, `north`, `west`, …). Because `drivers/input/joystick/xpad.c` maps the left and top face buttons by Xbox label (`BTN_X`/`0x133` for West and `BTN_Y`/`0x134` for North) while `drivers/hid/hid-playstation.c` and `drivers/hid/hid-nintendo.c` follow `Documentation/input/gamepad.rst` positionally (`BTN_NORTH`/`0x133` for North and `BTN_WEST`/`0x134` for West), `vde-pads` records `DriverConvention` alongside `Kind` so physical buttons and printed glyphs (`A/B/X/Y`, `Cross/Circle/Square/Triangle`, `B/A/Y/X`) match on every driver.
- **Live state, pure math and bounded motors.** Opening a `LivePad` queries the full initial key and axis state at once, loads the device's cached factory axis bounds so `raw` always reflects the true hardware range and `calibrated` applies settings once even if `vde-portal` already trimmed `EVIOCSABS`, resynchronizes live values on `SYN_DROPPED` without overwriting factory bounds, and coalesces high-rate events (default 16 ms) while waiting indefinitely without polling when idle and waking nothing when state is unchanged. Dropping `LivePad` wakes and stops the reader thread, stops any motor test and closes the device descriptor so a closed Settings page holds no device open. Motor tests (`FF_RUMBLE`) are clamped to three seconds and stopped on drop.
- **Stable per-gamepad settings.** `[gamepads."<id>"]` in `vde-config` keys each controller by its sanitized serial or Bluetooth address (`serial:...`), falling back to `vendor:product:version` and never to an `eventN` number. Older files load empty, default settings write nothing, and strange or out-of-range values fall back one by one.
- **Which way carries out what**:
  - **`EVIOCSABS`** (`drivers/input/evdev.c`, `evdev_do_ioctl`, called safely through `input-linux`): writes calibrated axis bounds (`minimum`, `maximum`, tightened for outer dead zones) and `flat` (inner dead zone) into the kernel's `input_dev->absinfo`. In `drivers/input/evdev.c`, `EVIOCSABS` requires write access (`FMODE_WRITE`) on `/dev/input/event*` rather than `CAP_SYS_ADMIN`; systemd-logind grants the active seat user write ACLs on joystick nodes via `/usr/lib/udev/rules.d/70-uaccess.rules` (`ENV{ID_INPUT_JOYSTICK}=="?*", TAG+="uaccess"`). Every program that queries `EVIOCGABS` on open sees the updated range and `flat`: SDL2 and SDL3's Linux `evdev` driver (`src/joystick/linux/SDL_sysjoystick.c`, `ConfigJoystick` and `abs_correct`, honoring `flat` when `SDL_JOYSTICK_LINUX_DEADZONES=1`), Wine and Proton (`dlls/winebus.sys/bus_udev.c` evdev fallback and `bus_sdl.c`), legacy `joydev` (`drivers/input/joydev.c`), browsers and native `evdev` games. Factory `AbsInfo` is persisted atomically under `$XDG_RUNTIME_DIR/vde/gamepads-abs.state` (bounded and validated on read), keyed by each connection's boot-unique `inputN` number (or sysfs inode), so restarting `vde-portal` after a crash never double-trims an already-connected gamepad, a clean exit restores the kernel's original ranges, and resetting settings always returns to the true factory range.
  - **`SDL_GAMECONTROLLERCONFIG` and `SDL_JOYSTICK_LINUX_DEADZONES`**: carries button remaps, stick and trigger swaps, and axis inversions (`~`) for SDL2 (`src/joystick/SDL_gamecontroller.c`), SDL3 (`src/joystick/SDL_gamepad.c`) and Wine/Proton (`dlls/winebus.sys/bus_sdl.c`) without creating a second device. GUIDs are built with SDL's `0xA001` CRC-16 (`src/stdlib/SDL_crc16.c` and `SDL_CreateJoystickGUID` in `src/joystick/SDL_joystick.c`, plus a CRC-0 line for older SDL2) and `ConfigJoystick`'s `BTN_JOYSTICK..KEY_MAX` button and `0..ABS_MAX` axis ordering. Neither variable is set when all gamepad settings are usual.
- **Why the other ways were not taken**:
  - **A virtual `uinput` gamepad with `EVIOCGRAB`**: rejected. `/dev/uinput` is `0600 root:root`; `EVIOCGRAB` only suppresses `/dev/input/event*` and never `/dev/hidraw*`, so Steam Input, SDL's HIDAPI driver (`src/joystick/hidapi/SDL_hidapijoystick.c`) and Wine's `dlls/winebus.sys/bus_udev.c` hidraw path would receive both the real device over `hidraw` and the virtual `uinput` gamepad over `evdev`, causing double presses; hiding `hidraw` would take away Steam Input and native DualSense/Switch features; and a forwarding daemon would break gamepads whenever it died and risks looking like cheating to anti-cheat checks.
  - **`EVIOCSKEYCODE` / `EVIOCSKEYCODE_V2`**: rejected. In `drivers/input/input.c` (`input_default_setkeycode`), keycode remapping requires a driver scancode table (`dev->keycodemax > 0` or a custom `setkeycode`), which `drivers/input/joystick/xpad.c`, `drivers/hid/hid-playstation.c` and `drivers/hid/hid-nintendo.c` do not expose (returning `-EINVAL`), and mutating scancodes globally on generic HID devices would distort positional layouts for other programs.
  - **Compositor / `libinput`**: `libinput` (`src/evdev.c`, `evdev_configure_device`) explicitly ignores `ID_INPUT_JOYSTICK` devices, and Wayland has no standard gamepad protocol, so the compositor stays out of gamepad input.
- **What does not reach which programs** (`Reach` and `Gap` in `vde-pads`):
  - Already-running programs do not re-read `EVIOCGABS` or environment variables until restarted (`Gap::AlreadyRunningPrograms`).
  - Programs reading `/dev/hidraw*` directly—Steam Input, SDL's HIDAPI backend (which uses its `'h'` / `0x68` driver GUID in `src/joystick/hidapi/SDL_hidapijoystick.c`), and Wine's `bus_udev.c` hidraw path—bypass `evdev`, `EVIOCSABS` and `evdev` SDL mappings (`Gap::DirectHidrawReaders`).
  - Non-SDL programs (raw `evdev`, `joydev`, browsers) ignore `SDL_GAMECONTROLLERCONFIG` button remaps, swaps and inversions (`Gap::NonSdlPrograms`).
  - Non-linear response curves and circular dead-zone shapes cannot be represented in per-axis kernel `flat` or SDL mapping strings without a virtual device (`Gap::CurveAndRadialShape`).
  - Devices whose event node lacks write access cannot take `EVIOCSABS` (`Gap::NoWritePermission`).
- **Wired into the session without a new process.** `vde-portal`, which runs in every session, watches `settings.toml` and manages the bus and systemd environment, owns `Pads::watch`: on session start, settings change and netlink hotplug it applies `EVIOCSABS`, persists factory ranges in `$XDG_RUNTIME_DIR/vde/gamepads-abs.state` (restoring them on clean exit), writes `$XDG_RUNTIME_DIR/vde/gamepads.env` (removed when empty), and publishes `SDL_GAMECONTROLLERCONFIG` / `SDL_JOYSTICK_LINUX_DEADZONES` to `systemd --user` and D-Bus (`surroundings.rs`) on an ordered worker thread outside its mutex so a slow bus never stalls `settled`. On a clean start with no gamepad settings nothing is written to systemd or the bus, while stale values left by an unclean previous session are cleared. `vde-programs` loads `$XDG_RUNTIME_DIR/vde/gamepads.env` beneath per-command overrides so launchers and panels pass updated mappings without logging out, and `vde-session` unsets or restores both SDL variables from `systemd --user` on logout.
- **How the Settings page listens.** `vde-settings` (`pages/gamepad`) only starts a `vde_pads::Watcher` and opens a `LivePad` for the selected gamepad while the Gamepad page is in sight; leaving the page, hiding or closing the window, unplugging the controller or choosing another immediately stops any motor test and drops both `LivePad` and `Watcher` so no device descriptor stays open. Device opens and rumble tests run on worker threads and post results back through `Post`, guarded by a generation counter so late arrivals after leaving or switching are dropped immediately and nothing ever blocks the thread that draws. `LivePad` coalesces high-rate reports and stays silent when state is unchanged, and the page's controller and stick-plot diagrams keep their last picture so an idle gamepad draws nothing anew; gamepad presses only update preview state or record a pending remap without ever moving window focus. Every tuning change, calibration and button remap is written solely through `Settings.gamepads[pad.id]` via `Change`, leaving `vde-portal` to apply it.
- **The picture of a controller is an SVG written anew** (`gamepad/taken_apart.rs`). Only what is seen goes into it (`Seen`: which drawn parts are lit, the sticks in quarters of a pixel, the triggers in whole ones, the colors), and the last picture is kept with it, so a report that changes none of these, such as the noise of a resting stick, makes no new one. Names, percentages and letters are laid over it in the window's own font. There are two bodies, one for PlayStation and one for all others, and a trigger with no axis of its own is full while it is pressed.

### Without a keyboard, and without a mouse

What `[ease]` turns on here costs nothing while it is off: `vde-portal` begins `vde-hands` as a setting is turned on and ends it as it is turned off, and the
compositor keeps no clock for it.

- **The on-screen keyboard is a program, its keys are the compositor's.** `vde-hands` draws it from the keymap and the layout it is told, so every layout of the computer
  is on it, with its AltGr and its dead keys, and says which key is struck by `strike` of `vde_hands_v1`. The compositor hears that where it hears a device, so sticky keys,
  shortcuts and programs take it for a key. It has no keys of its own, and a press on it neither moves them nor closes a menu.
- **Nobody else gets this.** `vde_hands_v1` is offered to the parts of the session and to the helpers they began (`Audience::Own`), as the one for questions is. It is a global of its own, so that a helper gets
  no more of `vde_shell_v1` for it. Programs in a sandbox, over X11 or begun by the person never see it.
- **It never reaches the lock.** While the session is locked or asleep no press of `vde-hands` is heard, what it held is let go of at once, and its window is not
  shown. A word it proposes is written by `write`, which is refused at a secret and at a question of the desktop as well, where it proposes nothing either.
- **The lock and the login screen have a keyboard of their own**, drawn in their own window by `Inside` of `vde-keys`. What is pressed on it goes to the field of the same process
  (`Desk::strikes`) and over no socket, so no door was opened for it: a program that could type into the lock would still need one. Of `vde_hands_v1` they take the keymap and the
  layout, and they strike nothing with it. What the lock shows moves up below the date for it, so that the field stays in sight. The lock shows it where the person uses one, the login screen remembers it for the computer.
- **It keeps off what is typed into.** Docked it is the first of the parts that keep an edge free, so windows and the panel end above it. A window that made way for it goes back once it is gone, unless it was moved meanwhile. Floating it lies where it was put, as shares of a
  thousand of what is free, and goes above or below the line of the text cursor where it would cover it.
- **Words are proposed by `vde-hands` alone**, from a list of its own or the dictionaries of hunspell, by what was typed since the last space. Nothing of it is kept or told to anybody.
- **The pointer is moved by keys in `Steering` of `vde-input`**, one for the number pad while Num Lock is off and for the shortcuts "Move pointer …". It goes faster the longer a key is
  held, up to the speed of `[ease]`, and is asked for a step only while one is.
- **A click by resting is the compositor's** (`dwelling.rs`). The pointer rests once it stays within a few units, the ring fills for as long as `[ease]` says, and then it clicks as a
  button would. It clicks once for each rest and not while a button is held by hand, and at the lock too, where the keyboard of the lock is pressed
  with it. After one click the next is a left one again. The ring is drawn into the picture of the pointer, so that only the pointer is drawn anew and nothing of a program.

## Programs that speak X11

**The compositor knows no X11.** `vde-x11` does: it holds the door the session opened (`DISPLAY`, a socket only the
person may use), starts Xwayland once somebody knocks, manages its windows, and tells the compositor of them over
`vde-x11-v1`, which only a part of the session may speak. Xwayland that crashes, or `vde-x11`, takes X11 programs along
and nothing else, and the next one starts at the next knock. Ten seconds after the last program left the server ends, so
a session without such programs pays for a socket.

- **To the compositor they are windows like others.** `Voice` in `shell/window.rs` says who is spoken to, `shell/x11.rs`
  turns what X11 says into title, bounds, state and family. Menus and hints are loose surfaces that lie where the
  program puts them.
- **A program that says when it has drawn a size is waited for, and a hung one is not.** Where a window keeps a
  `_NET_WM_SYNC_REQUEST` counter, `vde-x11` asks it to count when it has drawn, has Xwayland hold its commits back meanwhile
  (`_XWAYLAND_ALLOW_COMMITS`) and keeps the sizes that come until then, of which only the last is taken. After half a second
  it goes on without, until the window counts again. The compositor waits for nothing.
  Many games keep no such counter, and the X server paints a window black that it makes larger. There the X Present extension tells
  when frames were shown, and the second after the new size is taken for one drawn at it. A window that shows none is waited for
  once, a fifth of a second long.
- **No other X server takes the place of ours.** One that looks for a free number by itself (`-displayfd`, as `xvfb-run` and nested desktops do) removes
  the socket of a number whose abstract name is free, without looking whether anybody listens there, and no program reaches X11 from then on. So
  `vde-session` holds the abstract name too (`name_kept_from_others`), and never listens on it, as programs in a sandbox would reach it.
- **A game that sets a lower resolution gets one, and the screen keeps its own.** Xwayland writes what the program set each screen to on its
  windows (`_XWAYLAND_RANDR_EMU_MONITOR_RECTS`). A window that fills such a screen is made that large by `vde-x11`, Xwayland
  has it scaled up to the whole screen, and the compositor knows only the whole. A window that fills the screen is told that nothing is above
  it, as games wait for that before they believe their size.
- **A window that gives its title bar away, or takes it back, draws as much as before**; the window as a whole gets smaller or taller by the bar.
- **A window that does not answer is one window**, not the X server: its pulse is kept by the window, asked by `_NET_WM_PING`,
  and ending it is left to `vde-x11`, which kills the process the X server says is at the other end, where it runs on this
  machine, and cuts its connection.
- **A size is believed once it is drawn.** A window is told where it lies whenever that changes, since X11 programs place
  their menus by the screen, and what it asks for on its own meanwhile is not taken for a wish.
- **On a scaled screen the X server is a desk of real pixels.** Its density is the largest scale of all screens, so that X11
  programs are sharp on that one and scaled down on the others. It alone is told of screens that many times larger and of no
  scale, its surfaces count as that dense, and `shell/density.rs` turns every place and size that goes to it or comes from it,
  over `vde-x11-v1` too; `vde-x11` only ever sees pixels. What a program chose is rounded up to whole lengths, never down,
  so that no window is made smaller than it asked, and a menu or a pointer is drawn pixel for pixel on the screen it was made
  for. `x11-scale = "stretched"` under `[windows]` makes the density one for programs that draw no larger. No screen has a scale of its own there: each lies on that desk in pixels of the
  densest, so a program that drew by a sparser screen's own scale would come out too small on it.
- **Programs are told how large to draw, and how to look**, by `vde-x11`: `Xft.dpi` and the pointer in `RESOURCE_MANAGER`,
  and an XSETTINGS manager of its own for the scale, the theme of GTK, the letters and the pointer. It reads the settings file
  itself, and has written both before it says that it manages windows, which is when the X server lets the first program in.
- **The arrow is ours.** An X server on its own shows no pointer where a program chose none, so `vde-x11` gives its root window the arrow of the theme.
  A program that draws its pointer with Xlib takes its size from `XCURSOR_SIZE`, which knows nothing of the density. So `vde-x11` hears of each pointer that is shown by its
  name (XFixes) and, where it is smaller than the theme has it for this density, exchanges all of that name for the larger one (`pointers.rs`).
- **A game asks for the pointer before it is pointed at, and the X server only then knows whether it hides it.** A grab becomes a confinement, and a lock once the
  pointer is in the window and not shown. So where a window that has just got the keys is confined while the pointer is elsewhere, the X server is told for 50 ms that the pointer is in
  it (`ask_the_x_server_whether_it_locks`). The pointer on the screen stays where it is unless a lock comes of it: a game that is played has it back, and one that shows a menu leaves it.
  With each movement of a pointer it locked the X server says where its own is and commits nothing else, which is passed over, neither drawn, filmed nor put behind a picture that waits for the card.
- **A menu below the pointer is entered a moment after the button.** The X server passes on a new place of the pointer before a button it was told of
  earlier, and GTK takes a menu entered twice for one the person chose from. So where the button was let go over X11, what lies below is looked at
  20 ms later, or as soon as the pointer moves.
- **A grab of the keys is honoured for the window that has them.** Xwayland alone is offered
  `xwayland-keyboard-grab-v1`, and what it grabs for a virtual machine or a remote screen counts like a shortcuts inhibitor:
  only while that window is typed into, only where programs may take the keys of the desktop, and the shortcut that gives the
  keys back, leaving and going to another console still work. A menu's grab changes nothing. A window that places itself and covers a whole screen
  is typed into for as long as it holds a grab and no other window is used than the one it came above.
- **The clipboard goes both ways**, copied only when somebody pastes, and a program may read what was copied elsewhere only
  while an X11 window has the keys.
- **A menu of X11 may take the keys, a window may not.** Steam gives its menus the keys as they open and closes them once they lose them. So only
  a window that is not in front has them taken back, and where a menu is gone and nobody has them, which the root window is told, they go to
  the window in front again.
- **A menu that only thinks it has the keys loses them too.** SDL, and Steam with it, notes the keys as the menu's while the X server leaves them with the window, closes
  the menu once the window is told it has them, and does not let its window be dragged until then. So with a menu of its program open, a press on the window, and another
  window coming in front, takes the keys from it and gives them back, which it hears, and says its state once more (`takes_the_keys_anew`).
- **Things are dragged both ways**, and each side only speaks its own language. What a Wayland program drags over an X11 window is
  told to `vde-x11`, which owns the selection and speaks XDND to that window, a new place only once the last one was answered.
  Whoever drags in X11 grabs the pointer, so the pointer stays with the X server until the button is let go, and the compositor
  only says whether it is over something that is none of X11. There `vde-x11` lays an unseen window over the whole root, which
  hears what the program offers, and offers it as a source of its own. Escape reaches the program that drags, and where another
  window has the keys by then the compositor gives up for it.
- **X11 keeps no secrets among its own.** Such programs can read each other's keys and windows, as they can everywhere.
  They hear nothing meant for a window that speaks Wayland, for the lock or for the shell.

## Writing with an input method

The compositor stands between three parties and trusts none of them to be there a moment later. A text field speaks
`text-input-v3`, the one input method of a seat `input-method-v2`, and whatever types as a keyboard would
`virtual-keyboard-v1`.

- **Text fields follow the keyboard.** A program's field hears `enter` and `leave` exactly where its keyboard does, and
  one field at a time is written into. None is while the session is locked, so that nothing of the lock reaches an
  input method.
- **An answer is for the field it was written for.** A commit of the input method that is older than the last time it was
  told of a field, or newer than anything it was told, goes nowhere. One that only lags behind what the field has said
  since is passed on.
- **The keys are lent to the input method only while it writes.** Its grab takes them while a field is written into, not
  for one that says it holds a secret (a password, a PIN, hidden text), for a program that was given all keys, or for an
  input method that may not type back. The keys of the desktop are taken before it, and what the compositor strikes
  itself goes past it. A key is released where it was pressed. Every field of the
  toolkit for a password says so by itself, and one that loses the cursor lets the input method go.
- **What types as a keyboard reaches the window and nothing else.** Its keys are not heard by the desktop, so none locks,
  ends the session or goes to a console, and none reaches the lock. Its keymap is read into memory, at most a megabyte,
  and handed on as a sealed copy. The person's own comes back with the next real key.
- **What an input method shows lies by the text**, below it or above where there is no room, kept on the screen, above
  everything and only while a field is written into. A click on it, or on a keyboard on the screen, neither moves the
  keys nor closes a menu.

The toolkit asks for an input method once a field has told where its cursor is, so that a window without one takes no
keys from the keyboard.

## Colour

- **Work is done in linear BT.2020, D65**, which holds every gamut a screen is likely to have. Nothing is
  narrowed or clamped before the last step. What is drawn for corners near BT.709 keeps the same light in those of BT.709
  instead (`LightKept`), with less than 0 for what lies past them. A pure gamma is so steep at black that what a half float rounds off
  a bright red, spread over the other two channels by going to BT.2020 and back, would be three codes of green. In its own corners an
  empty channel stays empty, so a plain desktop is drawn to the very code a plane would show, and no matrix is needed for it. How far
  light is rolled off is still found in BT.2020, as the measurement does. A canvas that goes to other corners draws all of its light anew.
- **Every surface has a colour space**: what the client says over `color-management-v1`, that of an sRGB
  reference display where it says nothing. `Described` holds the corners, the curve and how bright white is, and takes a picture to the working space
  so that white is 1 in all of them. A picture that says nothing has a pipeline of its own (`picture_pixel`), one that says
  something another (`told_picture_pixel`), so that the long way of curves and tables weighs nothing on ordinary windows. In the
  long one the conversion is written once, inside a loop over the looks and their texels: written out for each of them it
  took a weak processor three seconds to compile, at each first start after an update of the driver. The shaders of pictures are compiled side by side.
- **A picture that says nothing is what a reference display shows: gamma 2.2** (`Signal::REFERENCE`, `Described::SRGB`), VDE's own
  colours among them. IEC 61966-2-1 has a curve in two pieces to write sRGB and a reference display of gamma 2.2 to look at it, and
  `color-management-v1` lists that display under `gamma22`. Pictures are made by eye on such screens. Taken apart by the
  two pieces, code 5 would be seven times as bright, so black text on dark grey was lifted wherever the screen did not undo it: on
  Display P3 and in PQ. Now the same grey is the same light on every screen, held by tests of `vde-color` and by drawn ones.
  `srgb` of the first version of the protocol, which calls it ambiguous, means the same. The curve in two pieces
  (`Signal::Srgb`) is for who names it: `compound_power_2_4`, `ext_srgb` of the first version, and ICC profiles that hold it, given by a program over the protocol
  or measured of a screen. In the file of a picture such a profile only says sRGB, and `vde-picture` reads it as gamma 2.2. A
  screen is told as `gamma22`, or by one of those two names where its measured profile holds the pieces.
- **Colours of programs can also come from an ICC profile** (`icc_v2_v4`). One reader in `vde-color` serves both the
  compositor and `vde-picture`, which takes sRGB's two pieces for gamma 2.2: version 2 and 4 RGB display and colour-space profiles with a matrix and curves (`curv`
  and `para`), undoing the `chad` matrix or Bradford from `wtpt` back to the profile's true white and corners. Curves
  within half an eight-bit step of sRGB's two pieces, linear or a pure gamma take those quick paths. Those within it of gamma 2.2 are
  exactly that, so direct scanout and the short shader still apply on a plain screen, where the two pieces are drawn; other
  parametric curves and smooth sampled curves (held in a 33-point monotone cubic table whose
  error against the profile is checked) are drawn per channel through the shader's quad buffer, and profiles whose
  curves cannot be met closely enough or that carry only lookup tables are refused with `failed(unsupported)`. A
  client's file is checked to be a readable, seekable regular file, never mapped, and read on a worker thread with
  positioned reads of only the header, tag table and needed tags so a slow or stalled file never holds the
  compositor. Profiles wait their turn: one is read at a time for each client, so a file that hangs holds up only the
  program that brought it, and at most 64 threads read altogether, those stuck for a client long gone included, past
  which clients wait in the order they came. At most 64 profiles of a client wait, as each holds a file open, and only
  one past that is told `failed(operating_system)`; a description destroyed, or whose client is gone, leaves the queue
  unread. The next is started on the compositor's thread as a result is delivered, never by a worker.
- **A window of VDE's own goes into half floats for a wide picture or a deep one, and only then.** While a picture with colours of
  its own is in what a window draws, and the compositor says over `color-management-v1` that the surface prefers corners past sRGB,
  its sheets are half floats in linear BT.2020 with white at 1 (`vde-wayland/src/colouring.rs`, `asked_for` in
  `vde-toolkit/src/stage.rs`). For a deep picture they are on any screen, as only the compositor knows how many bits the screen
  takes, and dithers once. What is brighter than the screen shows is rolled off as the window draws, to the brightest light of the
  description the compositor prefers over its white (`Brightness`), and the surface says that light (MaxCLL) with the buffer that was
  drawn for it, so the compositor need not measure nor roll off again. Where it takes no such description, that is up to white.
  Linear light takes parametric descriptions, the curve `ext_linear` or a power of 1, BT.2020 by name or
  by numbers, and a half-float layout that both the GPU draws and the compositor takes. Otherwise the GPU brings the picture
  to sRGB as it draws, clipped. A buffer says that it is in linear light (`Buffer::in_linear_light`), and the surface is
  described or no longer described in the commit that attaches it, so no frame has the wrong colours. The same shapes drawn
  either way look alike within an eight-bit step, or within the 0.02 % of white that half floats leave in a dark channel beside a
  bright one, which a drawn test holds.
- **How the numbers of a picture are written is said over `color-representation-v1`**: clearness already multiplied into the
  colours before or after their curve, or not at all, and a full or a limited range. The shader that draws pictures undoes it, and
  multiplies straight colours in before it mixes neighbours, so that what is clear lends none. A limited range is not shown as it
  is on a plane.
- **Films in YUV are turned into RGB by the shader**, NV12 and P010 alike, by the coefficients of BT.601, BT.709 or BT.2020
  (not of constant luminance), full or limited. That gives the signal the picture's own curve and corners go on from. Where a
  program says nothing it is limited, BT.709 or BT.601 under 720 lines, with the colour at the left (type 0). All six
  places the protocol names for the colour work, and an edge or a cut mixes in nothing from beyond it. `Yuv` in `vde-color` holds the numbers,
  both ways, and drawn tests hold the shader to it, and the one that writes films (`film.slang`) as well. What is said of RGB over a film, or of a film over RGB, the place of the colour
  included, is the protocol's `pixel_format` error at the commit. A film is always drawn, never put on a plane as it is.
- **HDR is a signal, not another way to draw.** The working space holds light past white anyway. A screen that takes
  PQ, and for which the settings ask, is given BT.2020 in ten bits with white at the nits the person chose. What is
  brighter than a screen can show is rolled off as BT.2390 says, for each picture by how bright it says it gets, and what is darker
  is left alone. A capture session uses the same pass: sRGB (its signal for gamma 2.2) and PQ are encoded and dithered for eight or ten bits, while
  linear half floats (`XB4H`) carry working light with white at 1.0, past white without clamping or dithering. A screen
  that refuses the signal goes on without it.
  A screen is told its brightest light as the brightest of a picture (MaxCLL), and as the brightest frame on average (MaxFALL)
  what its EDID says it holds on average, or 0, not known, where it says nothing of that.
  A screen is lit anew for HDR only when what it is told over the cable changes: how bright the person wants white changes the
  pictures alone.
- **A light of 0 is a light not said.** CTA-861, and the HDR metadata of Vulkan after it, write 0 where the brightest light
  of a picture or of a frame on average is not known. Said over `color-management-v1` it is taken as left out, so the light
  of the mastering display or the measurement decides.
- **PQ and linear light that do not say how bright they get are measured** (`light.rs` in `vde-color` holds the rule, `measuring.rs` and `measure.slang`
  in `vde-vk` the pass, `lights.rs` in the compositor what is known). Only what is drawn on a screen it could be too bright for is measured; linear light
  has no greatest value, so it could be for any screen. Until there is an answer 1000 nits holds for PQ, as 10,000 would turn its white grey, and
  for linear light whose white lies past 1, as in the scRGB of Windows. Where white is at 1 or below, as in VDE's own windows, the light
  the description ends at holds, so that white is not dimmed while it waits. A compute pass counts the greatest channel in working light,
  the very number `rolled_off` is given, into 512 even steps of PQ, from what is seen of the picture. It takes at most 512 by 288 looks, each at one
  texel, so a lamp smaller than 8 pixels of a 4K picture may be missed or counted for more than it is. On an RX 9070 XT it takes
  24 to 40 µs of the card, from 1080p to 4K, in ten bits or half floats, timed with noise in a tiled buffer and one pass after
  another (`what_measuring_the_light_of_a_picture_costs` in `vde-vk`).
  - The brightest light is what all but one look in 5000 stay under. The greatest value would let one bright speck dim the whole picture, and a
    lower share would cut off lamps and the sun. Light less than a twentieth past white counts as white, so that white stays white.
  - It goes up at once, as light past it is cut off. It goes down only once the picture has been darker for a second, and then slowly, by a tenth of
    the PQ signal a second, so that flicker does not pump. A cut is followed at once both ways, but not within a second of another. A cut is told from a fade
    by how far the light of the whole picture moved within 40 ms. All of it goes by time, never by frames.
  - The answer is kept for the surface, not the buffer, and goes with it, or once the program describes it otherwise or its picture is shown past the
    shader. No frame waits: the loop hears of the answer by a fence as of a capture's, and the frames after are drawn by it.
    It hears of it while another console is shown too, as a fence that nobody answers would keep it awake.
  - A picture is measured once. The answer has it drawn again only if a screen that shows it would look otherwise, by more than a twentieth.
    A still picture darker than the one before it settles on its own light after a second, with one frame. Then all is at rest.
  - Pictures taken of the screen use the answer there is, and none is measured for them, so what no screen draws is taken at that guess.
  - A card that cannot do the pass, or fails at it once, goes on at that guess.
- **How deep the colours go over the cable is said with every lighting.** Where a connector offers `max bpc`, it is set to ten
  bits for HDR and for a screen that takes them without, and to eight for any other, within what the connector takes, so that a
  screen another desktop left at six does not stay there. It is never raised past ten, which would cost bandwidth for nothing seen.
- **A screen without HDR gets ten bits a colour where all that lies on the way has them** (`fineness.rs`), so that the night light and a
  measured profile, which lie in a table behind the picture, leave no bands. The EDID has to say ten or more over the cable the screen
  hangs on (`Bits` in `vde-edid`): over DisplayPort by byte 20 of an EDID 1.4, over HDMI by the deep colours of HDMI's own block, never
  over DVI. One that says nothing has eight. What DisplayID says of it is left out, as Linux does not go by it and would send eight. The
  plane has to take ten-bit pictures in a layout the renderer draws, and `max bpc` must not end below ten. It is chosen as a screen is
  lit, and neither the night light nor a profile lights it anew.
  - `max bpc` is an upper bound. amdgpu tries the depths from there down until the link carries one, i915 goes down as the clock of the cable
    or the rate of the link asks, and Nvidia's driver has no `max bpc` and takes the most the link carries. A user program can read what became
    of it only in debugfs, as root, so it is not known.
  - So where the cable carries eight all the same, the card has to dither. amdgpu does, after its table and in space (`SPATIAL8`), and so does
    Nvidia's driver up to ten bits. i915 dithers for six bits alone, and would cut a picture dithered in ten-bit steps into bands wider than
    those of eight. A driver not known to dither is therefore sent ten bits over the cable while the picture stays in eight, as it was:
    the table then has finer steps to end in, and over a cable of eight all is as before.
  - Ten bits are nobody's wish, so they cost nobody anything. A refused lighting is blamed on them before HDR, the range, the table or the
    refresh, and the screen goes on in eight for as long as it is there. Screens behind one DisplayPort hub (`PATH`) share its link, which amdgpu
    refuses to overfill rather than go lower, so they stay in eight. Should another screen still find no room, as over a dock whose link no
    program is told of, all go to eight bits before it loses its mode, and stay there until the desktop starts anew.
- **The range of colours over a cable can be chosen per screen.** Where a connector offers KMS's `Broadcast RGB`,
  every commit that lights it sets the chosen range (`Automatic`, `Full` or `Limited 16:235`), bringing back whatever
  another desktop left there. A driver that refuses it goes on without it, and changing it is confirmed before it stays.
- **A change of a screen's colours is whole or not at all.** New buffers in another depth are made and corrected before the
  screen goes dark for them, and take the old ones' place last. Where any step fails, what was corrected already is put back, so
  the screen goes on showing the old colours, and only those.
- **The last step knows the display.** `Display::correction` takes the working space to the primaries the EDID
  or a measured profile gives, and `Transfer` encodes by its curve. It runs once, in one shader, or for a program's picture in the plane
  it lies on. A test holds the shader to what `vde-color` says.
- **A plane makes the same correction or none** (`chain.rs`). Linux lets a plane turn its picture through a chain of steps, `COLOR_PIPELINE`:
  curves known by name, tables, a matrix for light, a multiplier. `vde-color` knows nothing of KMS. It is told what each step can do, plans the way
  from the signal into light, through the matrix and out again, and passes every other step by. Then it runs the plan as the hardware would,
  with the points and the straight lines of each table and the matrix as the kernel keeps it, over some 11,000 colours, and compares with the exact
  correction. More than half a step off, of eight bits or of ten as the screen is drawn, and there is no plan: no plan, no plane, and the
  picture is drawn.
  - Of the ways out of light the exact curve goes first, then a curve with the table after it put right for the screen (a gamma of its own, a
    profile, a calibration no table of the card holds), then a table alone. A table over light alone is too coarse near black: with 4096 points
    it is more than a step off, and Intel's of 32 points more than ten. So AMD's planes hold it where they have a 3D table, which itself
    is passed by, and Intel's do not.
  - What is not planned: a picture that has to be rolled off, light itself and half floats, which go past the ends, HLG, whose channels depend on each
    other, YUV, and colours past the corners of the screen. Nobody says what a curve does with light below nothing, and `vkms` wraps it around.
  - The last table of the screen comes after its planes, so the night light and a calibration in it hold for both ways alike.
  - The steps of the CRTC (`DEGAMMA_LUT`, `CTM`) are not used. They would change the pointer and all else on that screen too, which is drawn
    in the screen's own colours already, and they share the table with the night light. They are set to nothing as a screen is lit.
- **An EDID is not trusted, it is checked.** Many are wrong. One that is damaged, or whose colours no panel
  could have, is taken for sRGB, and `Assumption` says why, so that `doctor` and the settings can show it. One that says no gamma
  has 2.2.
  What a screen says of HDR and of variable refresh in the blocks of CTA-861 is read from its CTA extension and from
  those that DisplayID 2 carries in a block of its own (0x81); where both say something, the extension goes first.
- **White is the panel's own, unless a white is chosen.** The panel's white point is adapted to by Bradford, so white
  stays as bright as the panel goes. A chosen white (`white` of a screen, 4000 to 10000 K, the CIE daylight of that
  heat) takes its place, with HDR too, and all is scaled so that no channel passes 1: never brighter than the panel
  can. The night light dims from the chosen white, by table and by matrix alike, never past it.
- **A measured profile wins over the EDID** while the screen is corrected: `profile` of a screen is the plain name of
  a file in `profiles/` beside the settings file, and a name with a path in it is refused. `Measured` in `vde-color`
  takes a display-class version 2 or 4 RGB profile with a matrix and curves that rise, reach white and start near
  black. The compositor reads it from a regular file of at most 32 MiB when the settings or screens change, never for
  a frame; one that cannot be used leaves the screen to its EDID, with one warning for each new reason. With HDR the
  profile is left out, its calibration too, as it was measured without.
- **The settings program copies a chosen profile, never points at it.** `ProfileFile` in `vde-color` is the one reader
  and limit for it and the compositor. What was checked is what is written, on the writing thread and under the lock of
  the settings, for its owner alone. The compositor reads again only when the settings change, so a copy never takes a
  name that holds something else. A copy says so in its name (`panel.copy.icc`). One that a change leaves named by no
  screen is removed, unless a trial of the screens may still give it back; a file put there by hand is never removed.
  The chosen white is apart from all this: it holds with HDR and with colours uncorrected.
- **A screen's curves are met by the short way or by a table.** Where all three meet the two pieces of sRGB or one pure gamma within
  half an eight-bit step, `Transfer` stays that. Otherwise each channel has 256 points from light to signal, even over
  light to the power of 1/2.4 and linear between them, within half a ten-bit step of the exact inverse (sampled over
  sRGB-encoded light, whose toe is straight, a pure gamma would miss black by many steps). The last pass reads them
  from the quad buffer. Programs are told the corners and the curve, or for a table the nearest pure gamma, as the
  protocol can name no curve for each channel.
- **The calibration of the card (`vcgt`) lies in `GAMMA_LUT` with the night light**: the night light's table first,
  then `vcgt` on its result, one table laid. Where the card has none or refuses it, `vcgt` is composed onto the curve
  of the last pass, and pictures are drawn. A table lent over `wlr-gamma-control-v1` replaces both, as calibration
  loaders expect. A `vcgt` that falls, is dark in its middle or at its top, or starts bright spoils the whole profile.
- **The night light is warm light, not a tint over the signal.** The screen's white moves to that of a black body
  of so many kelvin, black stays black. It is laid into the screen's own table (`GAMMA_LUT`), which decodes, dims each
  channel in light and encodes again, the same for SDR and PQ: nothing is drawn, a program's picture is still shown as
  it is, and the pointer's plane and variable refresh go on. Where a card has no table or refuses one, the last pass
  adapts by Bradford in the working space, and pictures are drawn while it is warm. A fade steps thirty times a second
  and then rests; an alarm of the wall clock wakes the next change, after sleep and a clock that was set too. Pictures
  taken of the screen are drawn apart and keep true colours. Sunset is that of the city of the time zone, as the machine's
  zone table places it, and nothing is asked of the network. A program outside a sandbox may lay a table of its own over
  `wlr-gamma-control-v1`: one program at a time for each screen, only where the card has a table, and the night light rests
  there until it lets go.
- **Colours for weak eyes are part of the same step.** `Sight` in `vde-color` is one matrix in light: grey by the light of each colour, or, for eyes
  weak in red, green or blue, what they lose of a colour moved to where they see it (Machado's matrices, then Fidaner's shift). Greys stay. It costs
  nothing for each picture, a program's own picture is not shown past it, and pictures taken of the screen keep their true colours.
- **The magnifier is a glass before the last step.** The whole screen is drawn as ever and only the last pass (`Glass`, a part of `Correction`)
  reads it from nearer, so that nothing is laid out or drawn anew and moving costs one pass. `Lens` follows the pointer at
  once and glides to where the person writes. While it enlarges, no picture is shown past the shader and the pointer is drawn
  into the picture. Pictures taken of the screen have their own canvases, which are given no glass, and keep the usual size,
  place and colours.
  - **It has three shapes** (`[ease.magnifier] shape`). Over the whole screen the place under the pointer stays where it is. A lens
    is the same reading, limited to a box (`Rimmed`) around the pointer of at most 480 × 320 and half the screen each way, held
    inside the screen, so that a click lands on what is seen there. A part of the screen is the upper third over its whole width,
    showing what is around the pointer or the caret in its middle; windows are not laid out anew. Once the pointer or the caret
    is in the third it lies on, it goes to the other third, and stays until they come into that one: the middle third changes
    nothing, so it cannot go to and fro at a border. A line of 2 in the theme's faint text
    lies around a lens and between a part and the rest, as the usual line is hardly seen by weak eyes.
  - **Light turned to dark** (`turns-light-to-dark`) is of what is enlarged alone. `vde_color::turned_to_dark`, which the shader
    is held to, takes each channel at gamma 2.2 and moves all three by `1 - most - least`, so that white becomes black, a grey
    is as far from the other end and a colour keeps its hue and strength: a red stays a red. What is brighter than the white of
    papers (HDR) is first brought down to it by scaling all three, so nothing ends brighter than that white. It is done on the
    light the shader has before the matrix of the screen, and so before the filters for weak eyes and the night light, which
    are made for what reaches the eyes: turned afterwards, what a filter moved into a channel to make it tell apart would be
    turned back into darkness.
  - **Keyboard focus** (`[ease.magnifier] follows-the-focus`, on by default) is heard over AT-SPI2 by `vde-portal` (`focus.rs`),
    and only while the magnifier is enlarging and that setting is on. The compositor tells `vde-portal` when to listen over
    `vde_focus_v1` (a part of `vde_shell_v1`, offered to shell parts alone). While wanted, `vde-portal` reads and switches on
    `org.a11y.Status.IsEnabled` (never `ScreenReaderEnabled`, so programs do not think a screen reader runs), connects to the
    accessibility bus, registers `object:state-changed:focused` and listens for `StateChanged("focused", 1)`. As soon as the
    magnifier returns to usual size, the setting is turned off or the compositor goes away, it drops the accessibility bus
    connection and puts `IsEnabled` back to what it was, unless a screen reader came meanwhile. Every bus call has a deadline, replies are bounded and checked as from
    a stranger, and a program that floods is coalesced to at most once per frame (16 ms) with its last word so nobody waits on
    it. For each focus event `vde-portal` queries the sender's PID and `org.a11y.atspi.Component.GetExtents(ATSPI_COORD_TYPE_WINDOW)`.
    The compositor checks that the PID owns the focused surface, places the extents relative to the focused window's content area
    (`picture`, excluding server-side title bars and client-side shadow margins) and cuts them to the window. In `Lens`, the newest
    of pointer moved by hand, caret and focus wins; a focus change right after a pointer click does not pull the view away until a
    key is pressed or the brief click grace ends; a focus already in sight whole moves nothing; a focus larger than the view shows
    its beginning; and it glides as for the caret or jumps when animations are off, across all three shapes. VDE's own windows
    (`vde-toolkit`) go the same way through `vde-aloud`, with no second path.
    - *Window-relative extents across toolkits*: GTK 4 (`gtk/a11y/gtkatspiutils.c`, `gtk/gtkwidget.c`) sums accessible bounds up to
      the root `GtkWindow`, whose border box excludes client-side shadow margins (`xdg_surface` window geometry). Qt 6
      (`src/gui/accessible/linux/atspiadaptor.cpp`) subtracts `getWindow(interface)->rect().topLeft()`, which is `QWindow::geometry()`
      (content area without shadows or server title bar). Chromium (`ui/accessibility/platform/ax_platform_node_auralinux.cc`)
      subtracts `GetParentFrameOriginInScreenCoordinates()` in DIPs (visible window geometry without shadow margins). `vde-aloud`
      reports bounds relative to the window content area as well. GTK 3 (`gtk/a11y/gtkwidgetaccessible.c`) subtracts
      `gdk_window_get_origin` of `gdk_window_get_toplevel`, so on CSD windows its extents are offset by the shadow margin. X11
      windows match by `_NET_WM_PID` when present and scale extents by X11 density; X11 programs without `_NET_WM_PID` or with
      nested X11 child windows that do not match the toplevel are not followed. Nor is a program in a sandbox whose line to the
      accessibility bus is carried by another process, such as `xdg-dbus-proxy` of Flatpak, as the bus then names that one.
  - **Everything pressed without a pointer** (`[ease] press-by-letters`, on by default, bound to `Super+U` as `Does::PressByLetters`
    and changeable in Settings) shares the accessibility bus lease (`A11yHub` in `crates/vde-portal/src/a11y.rs`) with `focus.rs`,
    so `org.a11y.Status.IsEnabled` is switched on only while either the magnifier or letter pressing needs it and restored afterwards
    unless a screen reader came meanwhile. Over `vde_press_v1` (`vde_shell_v1` version 10, offered to shell parts alone), the compositor
    sends the active window's PID and content size; `vde-portal` (`press.rs`) walks the active window and its open menus over AT-SPI2
    within strict stranger bounds (node and total deadlines, max nodes, targets, depth, children and cycle detection), judging by
    states and actions first and role second, clipping to parent containers and the window, dropping controls smaller than 2 px,
    and deduplicating co-located controls to the innermost one with an action. Only window-relative extents cross to the compositor —
    control names and contents are neither logged nor kept. The compositor (`shell/letters.rs`, `shell/press.rs`, `titles/press.rs`)
    assigns deterministic, prefix-free letters from the active keyboard layout's home row outward (easiest nearest the window middle,
    extending late batches without changing letters already shown), draws high-contrast inverted badges (`Wear::text` ground,
    `Wear::floor` border and letters, and muted typed prefixes) without overlap, swallows all keys cleanly while active so nothing
    leaks or sticks (Escape or the toggle key ends it, Backspace steps back, Shift with the last letter requests a right click),
    and cancels on focus change, window move/close, pointer click, scrolling, gliding, touch, pen, lock, login, and password/permission
    questions, never allowing remotes or macros to trigger or drive it.
    Right before pressing, `vde-portal` re-queries `GetState` and `GetExtents` so stale places are never pressed: it triggers AT-SPI2
    `DoAction`, `GrabFocus` for fields, or asks the compositor for a fresh-place click if neither works, and shows a brief notice at the
    foot of the window when a control is gone, cannot be pressed, or the program speaks no AT-SPI2.

## Frames

- **Each screen has its own `Clock`.** A 60 Hz screen never slows one of 144 Hz beside it.
- **A frame starts as late as it safely can**: the time it is shown, less the slowest of the last 32 frames of its
  kind, less a margin, less the blank of the mode. Input is read then, so what is shown is as fresh as it can be. The time a frame
  is shown is that of its first line, as the kernel tells it, and the card takes a new picture only before the blank in
  front of that line. The margin is 0.5 ms at first. A frame drawn in time and shown more than half a period late widens
  it by 0.5 ms, up to a quarter of the shortest period, and every ten seconds without one narrows it by 0.1 ms. A
  new mode starts over. A nested window has no blank.
- **What moves is laid for the refresh it is shown at**, not for the moment it is drawn (`draws_what_is_seen_at`), as the time between
  them changes with every frame. A movement begins one period before the next refresh (`begins_on`), so its first picture is one step
  along its curve, whenever within the refresh it was asked for.
- **One slow frame does not have the next ones expected late.** The slowest decides when a frame starts. When it is shown is told from it
  only if it fits into a period, and from the median of the last three otherwise.
- **Frames that take longer than a beat are drawn ahead, into a third image** (`Rhythm`, `Images`). With two images a frame of
  1.1 beats is shown every second beat, as the next one starts only at the flip. With three it starts as soon as the card is done
  with the last, while that one still waits for its flip, so frames come as fast as the card draws them.
  - The kernel takes one commit at a time for a screen, so what is drawn ahead is handed over once the flip before it is told,
    with its fence if the card is not done yet. The pointer's plane is moved with that commit and not while drawing. One picture
    at most waits, and the GPU has one frame of a screen at a time, so nothing blocks.
  - Such a frame starts at once and not as late as it can: any wait would let it slip a beat, and the rate would halve again.
    That costs up to a beat of age, and is why a card that keeps up never does it.
  - It begins once frames do not fit: one whose cost, margin and blank pass the period adds 4 to a weight, any other takes 1 off
    (`Strain`). At 32 the card is behind, at 0 it no longer is, so eight slow frames in a row begin it, 32 quick ones end it, and
    slow frames by turns do not have it come and go. The third image is made for the first frame that needs it and let go of once
    none was drawn ahead for ten seconds.
  - A program is told by its frame callback that it may draw again as soon as its picture is drawn, not only once it is shown, or one
    that waits for that would hold the rate at half. `presentation-time` and the lock still wait for the flip.
  - All else has two images: a picture shown at once, a refresh that varies (it shows a frame when it is ready, so a third
    gains nothing), and a picture shown as it is or on the plane above the rest. If one could go there, the next frame waits for the flip.
    A screen that goes dark, is taken away or gets other images forgets what waited. A refused commit of it is
    drawn anew as any other, without the third image for a minute if it lay there, as when no memory is left for one.
- **A frame that draws nothing has a cost of its own**: a picture shown as it is, or a change of planes alone, costs
  what passed from its start to the commit, not what the program drew it in. Its costs and those of drawn frames are
  kept apart, and the next frame is planned by the kind of the last one, so that a game begins late however slow the
  desktop was drawn before it. Once a screen is known to need drawing again, as when something comes to lie over the
  game, the frame is planned anew with what drawing costs. A change that could not be known of may miss one beat, which
  widens no margin. The margin learns from both kinds, each frame by its own cost.
- **The compositor goes before other programs**, so that a compile or a game that fills the machine does not make the desktop miss beats.
  The package gives it `CAP_SYS_NICE` for that and nothing else (`packaging/vde.install`), permitted but not in effect. It puts it into effect as
  it begins, opens the cards, raises its main thread's nice to -11 and gives it back before it hears any program (`Permission` in `vde-seat`).
  A program begun with a permission is hidden from the others of its person in `/proc`, so with it goes that too. What the login itself gave
  stays and is in effect: systemd hands every session `CAP_WAKE_ALARM`, a program begun with a permission from its file loses that unless the file lets
  it through (`all=i`), and Linux shows a program's `/proc/PID/exe` only to one that holds all it does. Without it the compositor would know none of
  VDE's own helpers.
  A thread the driver began by then
  keeps its share, as Linux lets a thread give back only its own, and threads begun later have the higher priority too. All they could do with the permission is
  to put work before other work. A card opened later, or anew after it was lost, is drawn on in turn.
  Without the permission, as in a build of one's own, a thread asks RealtimeKit for the same nice, or as far as the service goes, and the loop waits
  for none of it; RealtimeKit marks the thread reset-on-fork first, so what it starts later has the ordinary priority. It is a high priority
  and not a realtime one, under which a thread that runs for 200 ms in one turn is killed. The device that
  draws the screens asks for a queue of high global priority (`Priority::High`), never a realtime one, and is made without where that
  is not permitted, as to a process without `CAP_SYS_NICE` by the AMD driver. Toolkit programs, films and captures made in programs
  ask for nothing, and neither does the nested build. Without RealtimeKit or permission all goes on in turn, and `doctor` says which
  it is.
- **Xwayland goes before other programs as well**, as the mouse and the keys of most games come through it and a game that fills the machine would hold
  up its own. `vde-x11` asks RealtimeKit for it once it has begun, in a thread nobody waits for.
- **Moving the pointer draws nothing.** It lies on a plane of its own where the card has one, and only its place
  is told. A card that refuses that has it drawn with the rest. A program's new picture, surface or shape for it counts as a
  move, so no screen is gone through anew, and a new surface is told its screen and scale on its own; a frame in which only the plane changes still answers the cursor's frame callbacks, and
  a screen whose picture has the pointer drawn into it is drawn anew before the pointer goes back onto its plane.
- **A virtual machine's card is told where the pointer's tip is.** `virtio_gpu`, `vmwgfx`, `qxl` and `vboxvideo` hide the
  pointer's plane until a program says it knows `DRM_CLIENT_CAP_CURSOR_PLANE_HOTSPOT`, which `vde-kms` does; other cards
  refuse that and nothing changes on them. Their plane has `HOTSPOT_X` and `HOTSPOT_Y`, which are set with picture and
  place, turned as the picture is on a turned screen. Where there are such properties:
  - The host may draw the picture at its own pointer and not where the plane was put. So the plane is used only while the
    pointer is in the pixel the person's own input last named (`is_where_the_input_said`). Where a program locked or
    confined it or warped it, where it came back from another computer, and where another input moves it (a virtual
    pointer, control from afar, a pen), it is drawn with the rest until that input speaks again. Mutter and KWin leave it
    on the plane then; VDE does not, as the person would see it where it is not.
  - The picture is written into a dumb buffer (`Written`). The host copies the picture from one of those and from no buffer
    the GPU drew, which it shows as nothing at all. So it is drawn into memory that is read back, which waits for the GPU
    for a picture of that size each time the pointer changes its look.
  - A new tip is drawn as a new picture. `virtio_gpu` tells the host of the tip only when the plane's buffer is another.
  - A tip that lies outside the room of the plane is drawn with the rest.
- **What was shown when comes from the kernel's page flip**, never from a guess. It is told to clients over
  `presentation-time`.
- **Variable refresh** is for games unless the screen or a rule says otherwise: a browser that fills the screen would make a lit screen flicker for nothing.
  A window that fills the screen is taken for a game if it says so (`wp_content_type_v1`), asks to be shown at once, holds the pointer still while it
  fills the screen, is named as Steam, gamescope and Minecraft name theirs, or has a desktop entry that says so, for which `vde-launcher` is asked
  once for each program (`vde_icons_v1`). One that says it shows a film or a photo never is.
  It needs both the connector's word and a range in the EDID: the base block first, then the
  variable-refresh blocks of CTA-861 (AMD, HDMI Forum) and DisplayID (Adaptive-Sync), and lastly
  DisplayID's timing range limits. A frame is then shown when it is
  ready. One slower than the panel's longest period is shown again by the driver, so the panel never
  leaves its range. The refresh varies while a window fills the screen, always or never, as the settings say. While it
  does, the pointer moves with the pictures of that window and does not break their pace.
- **A game that asks for it does not wait for the beat** (`tearing-control-v1`). While it fills the screen its picture is
  shown the moment it is done, where the card can and the settings do not forbid it. Only the picture may change then: a
  pointer that moved, or a card that refuses, has that one picture wait as any other. So does the first picture in another format, as a game's
  in eight bits after the desktop's in ten: amdgpu and i915 refuse to change the format in such a flip, so it is not tried and counts as no refusal. After eight refusals in a row the
  beat is kept until something else fills the screen.
- **Nothing is drawn when nothing changed**, and only on the screens where something did. What lies below a window that
  fills a screen, or was put away, changes nothing there.
- **What fills a screen is shown as it is**, without being drawn again, where its colours are already written as the screen reads them, or the plane
  can make them so, and the plane can read it. Its program is told which layouts those are. A picture the plane refuses is drawn as any other, and so is a film that is said to be
  brighter than the screen, to be rolled off, unless its program wants its pictures at once as games do. Nothing is shown as it is past a correction
  it needs and the plane cannot make, nor through a filter for the eyes or the magnifier.
  - A plan (`planned.rs`) is made once for each plane, depth and change of colours, and its tables and matrix are given back with it.
    Every commit that lays a picture says how its colours change or that they do not, so that the desktop's own pictures, which go on the same
    plane, never pass through what was set for a program's, nor through what another desktop left. It is cleared in the commit that darkens a
    screen and where a plane is emptied. A screen let go of with it set goes dark first. The card is asked first, as for another size, and what it refused is kept
    with the plan. A flip that does not wait for the beat cannot change it, so the first picture in other colours goes with the beat.
  - amdgpu sends the pointer through the plane beneath it. So on any card not known to leave it alone (Intel's and `vkms` are) a picture whose colours
    the plane changes is drawn while the pointer is over it.
  - The layouts a program is told are those its own colours leave it, and it is told again when they change.
  - A picture of another size, as that of a game in a lower resolution, is laid on the screen's own plane and scaled there, where its
    shape is that of the screen within a pixel, as the plane would stretch it otherwise. The card is asked first (`TEST_ONLY`), never with
    a modeset and never on a dark screen. What it refused, there or in earnest, is kept by layout and size (`Refusals`, as for the plane
    above) until the screen is lit anew, and drawn. A later commit that is refused while the scaled picture is up, as one that moves only
    the pointer, blames the picture first, which is drawn in the same frame. A flip that does not wait for the beat changes the
    framebuffer alone, so the first picture of another size goes with the beat. A card may enlarge more smoothly or sharply than the shader,
    which is accepted; pictures taken of the screen are drawn as ever. A nested window scales nothing.
- **A picture that does not fill the screen may lie on a plane of its own above the rest**, one for each screen (`raised.rs`): the largest opaque,
  upright picture of a window that lies wholly on the screen with nothing over it but the pointer on its plane, neither a line nor a round
  corner, while nothing moves there and its colours are written as the screen reads them or that plane can make them so. It has to change often: four pictures within
  half a second in the same place bring it up, and only a frame drawn after two still seconds takes it down, so a still window never
  goes on and off. A game that does not wait for the beat is drawn, as such a plane always waits.
  - `vde-kms` gives every CRTC at most one overlay plane, for good, whichever screens are lit, so that screens that come and go never
    take one from another (`stacking.rs`). It must lie above the primary and below the pointer by `zpos`, which is told again with every
    commit where it can be chosen. A card that does not say `zpos` has no such plane.
  - Under it the primary holds the whole scene with the window in it, so there is never a hole. Going up and coming down is one
    commit with that scene; between them a new picture of that surface alone changes only the plane. `Stale` says in which surface
    alone something changed. What else changes is drawn as ever, and pictures taken of the screen are always drawn.
  - The card is asked first (`TEST_ONLY`). What it refused, there or in earnest, is kept by layout, sizes and place (the last 16) until the
    screen is lit anew. A commit refused while the plane is up, be it for a pointer over it, is drawn without it in the same
    frame, and is never blamed on the pointer or the screen. Three in a row refused in earnest end it until the screen is lit anew.
  - A buffer is held until the flip that replaced it. The program is told the layouts the plane takes, and keeps that advice until
    another takes its place, so that a menu over it does not have it make its buffers anew. `presentation-time` says `zero_copy` for what
    is shown as it is, on either plane, and for nothing else.
  - The commits are tried by an ignored test of `vde-kms` on any card with overlay planes that nobody uses, such as `vkms` in a
    virtual machine (which says no `zpos`, so the test chooses the plane itself). Another shows a picture on either plane with its colours changed,
    reads the screen back (`WRITEBACK_FB_ID`) and holds every pixel to half a step of eight bits from `vde-color`. `cargo xtask vm-test` runs both
    before its session starts. `vkms` knows the curve in two pieces alone, so a picture for a reference display, which would be eight steps
    off, is not tried there.
- **A program whose window nobody can see is told to rest** (`suspended` of `xdg-shell` 6): put away, on a desktop that is not shown,
  off every screen, or while the screens are locked or dark or another console is shown at once, and covered by opaque windows once that has lasted a second.
  It is told otherwise in the same message that brings it back. What is filmed on its own, or shown in the list of windows or
  from above, counts as seen. It is decided when windows, desktops or screens change and never while drawing (`shell/sight.rs`).
- **How quickly VDE answers is measured only when asked** (`VDE_MEASURES` names a file; without it there is no tally, thread
  or file). `vde-pace`'s `Tally`, one for each screen, is told times and knows no clock: latency runs from the kernel's
  time of the oldest input a frame answers to the page flip that showed it, a frame answers what was heard before it began
  and no earlier one answered, and what no frame began for within 100 ms is never counted. The pointer, fingers and pens
  belong to the screen they are on, keys to that of the window typed into (else the pointer's). A frame planned for a beat
  and shown more than half a period late missed as many beats as it is late, rounded (the shortest period where the
  refresh varies); one that could wait, was shown at once or is the first of a screen misses none. Cost is what `Clock`
  is told. A tab-separated line per screen is written for every ten seconds in which it showed something (with its next
  frame, so a still screen is not woken) and the rest on leaving, by a thread of its own behind a bounded channel:
  a slow disk loses lines, never frames (`measures.rs`).
- **A serial is not looked at**, as most programs hand on any they have. What it would prove is known better: a window is moved, resized or dragged from only while
  a button or a finger is down on it, and only the program that is typed into copies, opens menus or gets a token that brings a window up.

## The keyring

Programs keep passwords and keys with `vde-secrets`, which speaks `org.freedesktop.secrets` as `libsecret` knows it, and the portal `Secret` for
those in a sandbox. No keyring of another desktop is started or asked.

- **It is one sealed file**, `~/.local/share/vde/secrets`: XChaCha20-Poly1305 under a key of chance, and that key under one made from the password by
  Argon2id. All keyrings in it open and lock together. In front of what is sealed stand only numbers and keyed marks of what the entries are
  found by, so that a program that looks for its password while all is locked learns that it is there and waits, and does not make a new one.
  The key of the marks lies beside them, as it has to be there before the password is. So who has the file can count the entries and try out whether one is kept for
  an address or a name they guess, but learns no secret by it.
- **A file that cannot be read is told of before a password is asked for**, with why: damaged, of a newer VDE, or not reached. A backup is brought back over it with its own
  password and that of the login, which locks the new file. The old one is put aside first, and where that fails nothing is written.
- **A program that moved is said to have by the person.** What it kept, what it may read and how it is treated go to its new place. Where the new one has a rule already, that one stays.
- **An older file put back is noticed** (`seen.rs` in `vde-vault`). What is sealed has a name of chance and counts each time it is written, and the last count lies in
  `~/.local/state/vde/keyring-seen`, written only once the file is on the disk. A file of another name or a lower count is used as it is, as it may be all there is, and the person is told
  by a notice and above the page of `vde-keyring` until they dismiss it. What lay there from the day before may be newer and is put aside. The same is said where the file of the day before had to be used. Who puts back both files together, or the whole
  home folder, is not noticed, nor who takes the mark away, as then nothing says what came last.
- **How often an entry was read is counted by day**, for 30 days, inside the sealed file with the entry (`by_day` of `Item`): the day, how many readings and how many refusals, as three numbers and
  no more. Like the list of what was read it takes the same program within a minute as one. A file from before has none of it and opens as it did, and an older VDE that opens a newer
  file leaves it out.
- **It says when it will lock** where the person set a time (`locks_within` of `Listed`), and who listens hears that the time began again, but once a minute at most. Who is asked about just now is told as well,
  for as long as the question stands. Showing or copying a password in `vde-keyring` counts as use.
- **It is written whole beside the old one**, brought to the disk and then put in its place. The file of the day before stays next to it. One that is
  damaged, or of a newer VDE, is never written over. Where it cannot be written, as on a full disk, it locks all the same and is written once it is open again.
- **A new password means a new key of chance**, so who knew the former password and has an old file reads nothing that is kept afterwards. A file that
  asks for a cheaper key than VDE makes is refused, as its password would be quick to guess. Once the new file is written the one of the day before is
  removed, as it would still open with the former password; the next write leaves a new one.
- **The door of VDE's own programs is opened by `vde-session`**, before it starts anything, in the runtime directory and only where that is open to nobody else,
  and is handed to `vde-secrets` as its standard input. Who speaks there first looks at who listens (`Line::here`, `who_keeps` of `vde-kin`): it has to be the
  `vde-session` above them, or what that one started. Anybody else hears nothing, no key and no question, and the lock writes it down while the windows say that the keyring could not be verified.
  The same is said where it cannot be told who listens. So a program that takes the socket over keeps the keyring shut, and gets no key.
- **The password of the login opens it.** `vde-dm` holds that password for two minutes at most and hands over not it but the key made of it, once,
  to a process that the session itself began. `vde-lock` does the same after a right password, and the screen locks the keyring too unless the
  settings say otherwise. Under another login screen the first program that needs it has `vde-consent` ask. Once the password was changed the
  former one is asked for a single time.
- **A program reads what it kept itself.** Another one is locked out of it, as the interface has it, until the person was asked: once, always or
  not. A program can be allowed all or nothing for good, and who read what is kept.
- **The question says whether an entry is read, changed or deleted**, and leave for one is none for the others. Only reading is allowed for good. Who may read an entry and
  saves the very same again changes nothing and is not asked about. `SetSecret` and the attributes have no question of their own in the interface, so they wait for it, as a new name of a keyring does.
- **A no lasts until the program ends**, however often it connects and even where the keyring locks meanwhile. The program is told by its process and when that began, and where that is not
  known by its connection. "Once" lasts for the connection, or until the keyring locks. "Not now" to opening the keyring lets a program ask once more at once, then makes it wait 1, 5 and 30 minutes, counted by program with unknown programs as one; while it waits, its prompt ends at once as dismissed without opening a window. Opening the keyring by any way forgets the wait, and VDE's own programs never wait.
- **When another program already answers for `org.freedesktop.secrets`**, `vde-secrets` waits in the queue and shows one notice per session naming that program (or without a name where it cannot be told) and saying that VDE's keyring takes over once it is closed. The notice waits for `org.freedesktop.Notifications` on the bus without holding up start or answers, and is taken back once `NameAcquired` arrives. `vde-keyring` says who it is for as long as it lasts. The portal's name alone in other hands stays a line in the log.
- **A runtime that runs the apps of others is told apart by what it was given** (`runtime.rs` in `vde-kin`), or every app on it would read what
  another kept. A file called `electron`, with or without a version, that has no `resources/app.asar` or `resources/app` beside it is named
  `script:<path of the app>` after the first word that is no option, or `--app=`; with its app beside it, it is a program of its own. With
  `ELECTRON_RUN_AS_NODE` it is `node`. Chromium writes its words over as one title, switches first, so the title is read back, and the app is the first word
  in it that is a file or folder there is. `dotnet` is named by the `.dll` or `.exe` it runs, and `ld-linux` and `ld-musl` by the program they were given,
  which is then named as if it ran itself. What loads code in (`-r`, `-e`, `-i`, `-p` and their long forms for Electron, `--additional-deps`,
  `--additionalprobingpath` and `--depsfile` for `dotnet`, `--preload` and `--audit` for the loader) leaves it nobody. Where nothing is named, as in
  Electron's helper processes or `dotnet run`, the name is the runtime's own file, which nothing of the keyring goes by.
  A page that Electron is given is no app. `of_a_command` gives the same name for the same command, through wrappers too, handing on the words a wrapper was given and passing
  over a list of options it put together itself, as the launcher of Arch does with `"${flags[@]}"`. A wrapper whose words cannot be foreseen is named as the script it is,
  and the keyring then goes by what the runtime itself says it runs.
- **Programs of Wine are named by their `.exe`** in the same way, as `script:` and its place outside of Wine: `C:\…` is looked up in the `dosdevices` of its `WINEPREFIX`, or of `~/.wine`. What is no
  file that can be found so, as `wine notepad`, is nobody, and Wine itself goes by its own file.
- **What was kept under a runtime's own name goes over one entry at a time.** The app is another program than the runtime, so it is asked about like
  anyone. Where all it asks for was kept by a runtime of the same kind, whatever its version or folder, the one question is whether these become its own (`Doing::TakesOver`), with no
  "once"; where other entries are among them, "Always allow" makes its own what the very file it runs on kept. The runtime keeps no leave by it, and a no moves nothing. No Flatpak
  and nobody who cannot be told is asked about so. Rules for the runtime as a whole stay written and count for no app on it. Powers given to
  `electron` are asked anew for each app, and what was refused to it holds for each until the app has an answer of its own (`names_of`).
- **Whether it asks at all lies in the sealed file** and is changed only through VDE's own door, as any program with the home folder can write the settings. What the settings said before is
  taken over as an existing keyring opens for the first time, or once they can be read, and their line goes once the keyring is written. A new keyring always asks.
- **A program that cannot be told is nobody** (`?`, such as `python -c`, or one that closed itself to inspection). It is asked about each time it comes,
  even for what one like it kept, and nothing is offered to it or kept for it for good. Only the connection that kept an entry reads it back unasked.
  So is one in mounts of its own that is no Flatpak, as there any file can have any name, and one that says it is a Flatpak where Flatpak itself keeps nothing of it under that number in the runtime directory.
- **Who is behind a connection** is looked up by the process the bus names, held by the descriptor of it the bus gives where it does, so that a number that was used again names nobody.
- **Programs built on Chromium are told of the keyring** when VDE begins them, as they take one only on desktops they know by name and otherwise keep
  passwords under a key everybody has. They are known by the files that lie beside them (`chromium.rs` in `vde-programs`), and what the person set instead stays.
- **This holds back the curious and not the wicked.** A program is known by the file the kernel says it runs from, or by its sandbox. Outside a sandbox,
  one that runs as the person can start another's program and borrow its name. Only a sandbox is a wall.
- **Names of entries are not called out.** A change is told to the programs that may read the entry, and the others hear no more than its number. Who was not asked about yet
  finds an entry by attributes it knows, but reads no name or attribute of it; they are told once it is allowed. That it finds the entry has to stay: `libsecret`, Chromium and Python's
  `SecretStorage` search first, unlock what they found and read it then, and where nothing is found Chromium makes a new key and can no longer read what the old one sealed. None of them needs a
  name or an attribute before. A program that was refused finds nothing and sees no entry listed, also while all is locked: whom the person set to never stands as a keyed mark in front of what is
  sealed. Where it keeps an entry with the attributes of one it was refused, it gets one of its own beside it and no answer that tells of the other. A question that came to nothing ends with an empty result
  of the kind that was waited for, as `libsecret` waits for ever on any other.
- **No program fills the keyring**: an entry takes at most 1 MiB, all of them 10,000 and 16 MiB, one program makes at most 20 of the 200 keyrings, and of
  the sessions and questions of one program the oldest go once there are too many.
- **A keyring is renamed or removed once the person said so**, by one question that says what would become of it. Who made it does as they like with it,
  and removes it unasked where they may delete all that is in it. `libsecret` waits some 25 s for a new name; what is said later still counts.
  Which keyring is the usual one is asked about even where a program made that keyring. A question that its program took back is no answer of the person.
- **Files connects to the keyring as it starts and stays on that line**, as it closes itself to inspection once a password field is shown and could not be told after that.
- **`vde-kin` tells the programs of VDE from all others** by who started them, for the compositor, the keyring,
  `vde-notifications` and `vde-dm` alike. Only they may change
  who reads what, or see everything.
- **What KDE's wallets hold comes over once, when the person asks for it.** `vde-wallets` copies a wallet and what lies beside it into a folder of the
  runtime directory that only the person may enter, reads the copy and takes it away again; nothing of KDE's is written. What the entries are
  found by stands in `<wallet>_attributes.json`. An entry that has nothing there gets what KDE itself would give it, and the keys of Chrome and Chromium what
  those browsers ask a secret service for. It reaches the keeper as a sealed copy does, so what is in the keyring already stays as it is, and it belongs to no
  program: the first that wants to read an entry is asked about.
- **GNOME's keyrings come over the same way** (`keyring.rs` of `vde-wallets`), read as they lie, since one file is all there is. A keyring is AES-128 under a
  key mixed by SHA-256 and says by an MD5 sum whether it was opened. One without a password is plain text, in which GNOME writes secrets unescaped, so what
  follows one goes on until a key that is known. The files in `tests/keyrings` were written by GNOME's own daemon.
- What is told to last for the session is held in memory alone. Every secret is wiped when it is let go of, and other programs cannot look into
  `vde-secrets`.
- **Its memory is never swapped out** (`memory.rs`). `mlockall` cannot do it: a person may lock 8 MiB, threads alone reserve more than that, and each later allocation beyond it would fail. So it
  has systemd put it into a scope of its own with `MemorySwapMax=0`, which needs no right. It then begins itself anew, so that no page from before is left, with the allocator of glibc told to write over
  all that is freed. That wipes the buffers of D-Bus too, which hold what a `plain` session sends and nobody else could reach. `vde-consent` is begun without that. Without systemd or
  glibc it says so in the log or goes without, hibernation writes all memory to the disk as it does everywhere, and what the bus itself held is not ours to wipe.

## What `ssh`, `git` and `sudo` ask

The session names `vde-askpass` in `SSH_ASKPASS` and `SUDO_ASKPASS`, with `SSH_ASKPASS_REQUIRE=prefer`, where the person has set none, and
unsets in systemd what it set once it ends. `git` asks by `SSH_ASKPASS` too, so `GIT_ASKPASS` is left to the person. The question is read,
`vde-consent` puts it to the person, and what is to be remembered is kept in the keyring over `org.freedesktop.secrets`, the passphrase of a
key under the names `gcr` looks for. So VDE writes no cryptography of its own for this. Where no agent is already named in `SSH_AUTH_SOCK`,
no socket of another agent (`ssh-agent.socket`, `openssh_agent`, `gcr/ssh`, `keyring/ssh`, `gnupg/S.gpg-agent.ssh`) lies in the runtime
directory, and OpenSSH's own `ssh-agent` is on the path, the session begins that system agent in the foreground on a socket under its own
private folder in the runtime directory, names it in `SSH_AUTH_SOCK` to the shell, the bus and systemd, and unsets the variable once the
session ends. OpenSSH does not take over the socket of an agent that crashed, so `vde-supervisor` clears it before each start. It runs the system's own `ssh-agent` rather than writing one so key handling stays with OpenSSH, adds no key by itself, and
stays away at the login screen or where the socket path would reach the 108-byte limit of a Unix socket.

- **`ssh-keygen` is answered from memory only while it signs** (`-Y sign`, as `git` begins it for a commit), as with the same passphrase it would also take it off a key or show the key. It asks
  once and ends, so a wrong answer would never come back to be told of: what is typed or remembered is tried first by the same program, which hears it over a pipe (`trial.rs`), and one that does
  not open the key is not kept, and forgotten if it was.
- **What is remembered goes only to the tool that uses it.** The parent has to be the very file of `ssh`, `ssh-add` or `git-remote-http` of
  the system, left alone (no tracer, nothing mapped that is not of the system), and holding the reading end of the pipe the answer is written
  to. Plain `git` is not believed, as `git credential fill` prints what it is given. A password of `sudo` is never kept, nor a PIN, a code a
  server asks for, or a yes about a computer that is not known.
- **It is not given twice to one process for one thing**: a question that comes back was answered wrongly. `git` gives up after one try and
  tells only its credential helpers, so `vde-askpass` is named to it as one that hears `erase` alone and never says a word.
- **This keeps out who asks `vde-askpass`, not who steers the real tool.** A program that runs as the person can hand `ssh-add` an agent of
  its own, or `ssh` a server of its own. Only a sandbox is a wall.

## A finger in place of the password

The lock and the questions of polkit take a finger where `fprintd` has a reader and an enrolled finger. The password works all the time.
So does the login screen, for who turned that on. All of them take [a security key](#a-security-key-in-place-of-the-password) too. Cards are *(open)*.

**At the lock, `vde-lock` decides, and believes root's `fprintd` alone** (`fingers.rs` of `vde-status`).

- It asks on the system bus at its own socket, `/run/dbus/system_bus_socket`, never where `DBUS_SYSTEM_BUS_ADDRESS` points, as that variable is the
  person's to set. Whoever owns `net.reactivated.Fprint` there has to run as root, and is then spoken to by its unique name.
- The lock opens on one thing: the signal `VerifyStatus` with `verify-match` and done, from that unique name, of the reader that was claimed, during
  the verification the lock itself started. Any program may send a signal to any other on the system bus, so the sender is checked on every one.
  A reader that is unplugged, a daemon that dies, a bus that goes or an answer nobody knows ends the listening and opens nothing.
- It listens once the session is covered, stops while the screens rest (after a minute without input at the most) and while the computer sleeps,
  and takes the reader again after. Five wrong fingers end it for that lock, whatever rests or sleeps between. Where there is no reader or no
  finger, it asks once and again only after a sleep.
- A finger gives no password, so the keyring stays as the lock left it. Where it locks with the screen, which is usual, it asks for the password
  when it is first needed.
- What a program that runs as the person can do anyway: claim the reader so that the lock cannot, switch the finger on again in the settings, or
  end `vde-lock`, which leaves the session locked. It cannot answer as `fprintd`, and it cannot look into `vde-lock`. Enrolling a finger is
  asked of polkit by `fprintd`, so it takes the password or a finger that is there already.

**For polkit it is PAM that takes the finger, and VDE invents no way around it.** An agent cannot say yes: polkit's own helper runs PAM as root,
and with `pam_fprintd` in the stack of `polkit-1` it is that helper which waits for the finger, before it asks for any password. `vde-consent`
reads PAM's files (`pam.rs` of `vde-password`) to know whether it will, and then shows what PAM says of a finger as a sign and plain words. A
password typed meanwhile stays in the field until PAM asks for one.

- **Nothing is asked of PAM before the question is on the screen**, so that no question that waits behind another takes the reader.
- **Where a finger or a security key could answer, a question waits while the session is locked**, and one that is on the screen when it locks is
  called off. Otherwise the finger that was meant to open the lock would allow what nobody sees. A cancelled question is gone for polkit, so a
  helper that still waits for the finger can allow nothing.
- While a question is on the screen, a finger on the reader allows it as soon as it is read. No key does that, as one may be under way to a window.
- **The switch in the settings writes `/etc/pam.d/polkit-1`**, by `vde-helper` with its own action of polkit: `pam_fprintd` as sufficient, then the
  stack the system ships, included and not copied, so updates of it hold. It is for everybody on the computer, and a finger then skips what else
  that stack asks. A file that somebody else wrote is never changed or removed, and where the system takes a finger already the settings only say so.

## A security key in place of the password

The lock takes a security key of FIDO2 that was added for it in Settings → Security. [The login screen](#logging-in) and the questions of polkit take one too, where that was
turned on. `vde-fido` speaks CTAP2 over the kernel's `hidraw` in Rust, without `libfido2`: the framing of USB, the commands and the two protocols of PINs.
What a key signs is checked by `vde-proof`.

- **The key is made for VDE and no website.** Its relying party is `vde-lock`, which is no domain, so no page can ask for it. Only its
  public half is kept. Where the key has a PIN or reads fingers of its own, it was made with that and has to show it every time. A key with
  neither opens the lock by a touch, and Settings says before and after that whoever holds it can unlock. It neither signs in nor answers polkit.
- **Each time is a new challenge** of 32 bytes by chance, drawn inside the call that checks the answer. The answer has to name `vde-lock`, say
  that the key was touched, say that it knows who holds it where that is required, be signed by the key that was kept, and count more than it
  did before where the key counts at all. A count that went back may be a copied key: it opens nothing and is said.
- **Which keys open whose lock only root writes**: `/etc/vde/security-keys/<number>`, which names the person too, so that a number given to
  another does not bring the keys along. `vde-helper` writes it under its own action of polkit, which asks for the person's own password
  each time, and only for whoever asked (`PKEXEC_UID`). Settings starts the helper first, and talks to the key only once the helper says the
  password was given. The lock reads the file only where nobody but root could have written it. How far each key counted since is kept by the
  lock in the person's state folder.
- **A PIN goes to a key only once the person chose the key.** The field stays that of the password, so that a password is never sent to a key,
  where it would use up one of eight tries. "Use the security key" turns it into the field of the PIN, and it is emptied at every turn. A key
  that needs nothing typed is asked at once. Where a key that wants a PIN is plugged in beside one that needs a touch or a finger, both are
  offered at once; where several keys want a PIN, a PIN goes only to the one plugged in last (or the finger key that last fell back to its
  PIN), and is never retried on another.
- **Nothing waits for a key and nothing asks in a loop.** Every plugged in key that was added is found, not only the first. One watcher thread
  waits on its orders, on udev's word of what was plugged in, on idle PIN keys going away and on replies from workers at once, and each key
  that is asked runs on a worker of its own. All keys that need a touch or a finger are asked together; whichever is touched first opens the
  lock once, and the watcher calls every other off and joins every worker before opening, resting, sleeping or leaving so that none keeps
  blinking, signs later or outlives it. What goes wrong with one key leaves the others asked, and only a suspected copy (`MayBeACopy`) is still
  shown over a working key. Only `hidraw` devices that describe themselves as security keys are opened, which is read from `/sys` without
  opening any. It looks once the session is covered. While the screens rest or the computer sleeps it calls every key off, listens to nothing
  and looks for nothing. The limits are kept per key: a key that is not touched is asked again at most eight times, one that keeps failing
  three times, and a finger key falls back to its PIN after three wrong fingers.
- A key gives no password, so the keyring stays as the lock left it, as with a finger.
- What a program that runs as the person can do anyway: talk to a plugged in key so that the lock cannot, use up its PIN tries until it is
  blocked, set the kept counts back, which leaves a copy to be told only by the count the key had when it was added, or end `vde-lock`, which
  leaves the session locked. It cannot add a key, as that takes the password. It may have a key sign for `vde-lock`, which is worth nothing, as
  the lock takes only an answer to its own challenge, from a device it opened itself.

**For polkit it is PAM here too, and the agent only carries.** The switch in Settings, by `vde-helper` under an action of polkit that asks an administrator, puts two lines before
what the system ships in `/etc/pam.d/polkit-1`. Both are `pam_exec` of `vde-helper answers-polkit`, which runs as root below polkit's own helper.

- **The first says a challenge**, as `pam_exec` hands on what a program writes: `vde-consent` hears it as a word of PAM, never shows it, and has the key sign it. **The second
  takes what was typed**: where that is an answer of a key it is checked and is enough, and where it is a password it goes on to the stack of the system.
- **The challenge is kept nowhere.** That unit of polkit may write nothing, so both lines work it out: HMAC of a secret only root reads (`/etc/vde/polkit-seed`), over the process
  of polkit's helper, when it began, the boot and the name. Another question is another process, so an answer is good for one question and no later one.
- Somebody else's agent or a program that runs `polkit-agent-helper-1` itself hears a challenge too. It can do nothing with it but have a key sign, which takes the PIN or a finger.
- Who did not turn it on, and who has only a key that is content with a touch, is asked for the password as ever, and no challenge is said.
- **The key is asked only while the question is on the screen**, the session is open, and that person is the one chosen. "Use security key" turns the field into that of the PIN.
- Where a finger is taken too, PAM waits for it before it asks for anything. A key that answered meanwhile counts as soon as the reader has given up *(open)*.

**Settings looks after a key**: which passkeys lie on it, each taken away by itself, its PIN set and changed, fingers of a key that reads them added and taken away, and all of it emptied.

- It is the person's own key and none of this needs a right, so no helper takes part. A list is read only after the PIN, which is sent once, and the leave the key gives for it ends with the page.
- **Emptying a key asks first and says what goes with it.** The key itself wants to be plugged in anew and touched within seconds. VDE looks that it is the same one: the same name, and
  holding what of ours it held. Another one is left alone.
- A key that was emptied opens nothing here any more. Its entries are offered to be removed, as they would only stand there.

**It is tried with a key made of software.** `cargo xtask keys-test` starts a virtual machine without a graphics card, gives its kernel a key by `/dev/uhid`, and goes the whole way: udev
tells of it, `vde-helper` adds it, `vde-dm` as it is shipped lets in by it, real polkit in its own sandbox is answered by it and refuses what was signed for somebody else, and the login
screen is asked for over the bus by who may and who may not. What draws is left out of it.

### What somebody could do

| | With the session open and the person away | With another account here | With the computer in hands |
|---|---|---|---|
| Signing in with a key | Cannot turn it on: that is a question of polkit to the person. Adding a key is one too. | Nothing. `/etc/vde` is root's, and a key that is theirs belongs to their own name. | Needs the key and its PIN or finger. The key locks itself after eight wrong PINs. |
| Signing in with a finger | The same. `fprintd` asks polkit before it adds a finger. | Could hold the reader, so that it is silent. | Five tries, then the password. As good as the reader is. |
| The lock | Is not there yet. Whoever sits at an open session has it. | Nothing. | A key that is content with a touch opens it, where one was added and is at hand. Settings says so. |
| Questions of polkit | Has to have the key and its PIN or finger. A program that runs as the person could ask by an agent of its own, and wait until they touch and prove themselves for something else; it could wait for their password as well. | Nothing. A challenge is for one name, and only root writes who has which key. | The same as with the session open. |
| The login screen over the bus | Locks the session and leaves it. | Is refused. | Is the button that the lock has as well. |
| The keyring after a changed password | Nothing. | Nothing: both keys go once, to a process the session began. | Has to know the old password, which was asked for before it was changed. |
| Looking after a key | Without its PIN sees its name and can empty it, as anywhere. | Cannot open it while somebody else sits there. | The same as with the session open. |

## Phones

`vde-tether` is the line between a phone and the computer. Both ends of it are in the one crate, so each is tested against the other. `Phone` calls and `Computer` answers. It has
two layers:

- **What is said** (`shake`, `sealed`, `frames`, `words`, `talk`, `carry`, `dns`, `kept`) knows neither socket nor clock: bytes and a time go in, bytes come out.
- **The engine** (`engine/`) owns the sockets. One thread runs all lines of words, one more tells what happened, and each file that is carried has a thread of its own. No call
  waits for the network. `stop` alone may take up to 0.6 s, as it says goodbye.

**Being paired.** The code is the text `VDE-PHONE:` and letters of base32: the computer's key, a secret of 128 bits for this one time, a port, up to four addresses and the name
where there is room. Capitals and digits alone make a QR code of 41 squares a side, which a camera reads off a laptop at arm's length. An app registers the scheme in small letters too. It
lives for `Settings::code_lives`, is good for one phone, and one wrong secret ends it. A line that breaks halfway costs nothing: the same phone may come again with the same code
until its time is over. Should nobody come, `CodeEnded` says why.

**Noise XK, and XKpsk3 to pair.** In both the phone sends its own key only after the computer proved that it holds the one from the code, so who poses as the computer learns nothing of the phone,
and nobody who listens can tell which phone calls. IK would save half a round trip and give that away to whoever gets the computer's key later. The secret is mixed in at the
third message, so the computer knows there and then whether it was right. The version and the features of both sides are told inside sealed messages, and what comes before them, a mark and a
generation, is bound to the handshake: nobody in between can talk a side down. A record is at most 65535 bytes, records are counted, so none can be left out, repeated or swapped, and the
key changes every 65536 of them.

**A word arrives once, and in order, however often the line breaks.** Each side numbers what it says and confirms what it heard. After a break both say how far they got and only the
rest is said again (`talk.rs`). A word lasts as its kind asks for (`Lasts`): a link or a notice always, the battery and the clipboard until there is a newer one, a press on a button for 10 s, and a
move of the pointer for this moment alone, unconfirmed. At most 2048 words or 8 MiB wait for a side that is away. They wait in memory: what has to outlive the process is
kept by the program and told again. A long word goes in pieces, and short ones pass it by.

**Coming back.** The addresses it was reached at, those found, those typed and those the computer told are called 60 ms after one another, and the first that proves the key wins. In front
it waits at most 0.5 s between tries, and behind at most 5 min. `look_up` tries at once and doubts the line there is: one that does not answer
within 0.5 s is given up. The program calls it when the network changed or the phone woke up. A second line of the same phone takes the place of the first without a word lost. A gap shorter
than 1.5 s is told to nobody (`Settings::grace`).

**Found by a sign that changes every day.** The computer announces `_vde-phone._tcp` over mDNS under a name made of its key and the date in UTC, so only who knows the key can tell whose it is; yesterday's and
tomorrow's count too, for clocks that are wrong. It announces nothing while it knows no phone and shows no code. The phone asks from a port of its own, without joining the group, which needs no permission for multicast on
Android. On iOS only Bonjour may look: there the app hands over what it found (`found`), and the same door serves Android's `NsdManager`.

**The port is 23833**, which IANA has given to nobody. If it is taken the computer listens at the one it had last, then at any, as it is announced anyway.

**Files have lines of their own**, always called by the phone, whichever side gives. One transfer is any number of files and folders. The side that takes says from where it goes on. Every file is
checked as a whole by BLAKE3, and one that was spoilt is asked for again, three times at most. `IntoFolder` writes into a hidden folder beside the place it goes to, and only what is whole
is moved out, by a name that is free: nothing is ever overwritten. What was half there is found again even after the program began anew, if the transfer has the same id. Names from the
other side go through `safe_name`, which makes a name safe on every system (including Windows); when landing directly into a folder on a native Linux filesystem, `IntoFolder` keeps names
as they are where only Windows forbids them (such as `:` or `CON.txt`), while applying the full Windows rules on Windows and on FAT, exFAT, NTFS or SMB/CIFS mounts on Linux. Words are
marked as more urgent than files (DSCP AF41 on Unix) and keep a small send buffer, so they pass a file by.

**Two processes may be the same phone.** iOS runs the share sheet as a process of its own. It opens an *errand* (`Phone::on_an_errand`): the same key, a line beside the main one that replaces nothing, and
nothing it learns is kept, so the two never write the same file. If it has to end before its file is over, the app offers the same transfer again under the same id.

**Each side enforces what it allows.** `Known::may` is what the other may do here, `Known::allows` what it lets this side do. A word that is not allowed is refused where it is told and
dropped where it is heard. Who is forgotten is told so, at once or as it next calls; the computer remembers the keys of the last 32 for that.

**What is kept** is one value of bytes with its version in front (`Kept`), given to a `Store`. It holds the private key, so it belongs into the Keychain, sealed by a key of Android's Keystore,
or sealed with DPAPI on Windows.

**When somebody is near.** `Near` comes once both sides have said who they are, so what is allowed is known by then and an app may tell its state there and then. Its `is_fresh` says that one side had
forgotten what was told before, such as after a start: then everything that lasts, the battery, the notices and what plays, is told anew.

**Browsing the phone's files** (`sftp/` and `engine/browse.rs` of `vde-tether`). A pure-Rust SFTP version 3 server lives in
`vde-tether` itself so it is tested on Linux against hostile requests. It exposes only the named roots offered by the phone's
`BrowseProvider` (such as "Internal storage" and an SD card) under `/`, refuses writes at `/` and cross-root renames, hides
configured subpaths (`Android/data` and `Android/obb`, case-insensitively), and caps open handles (64), in-flight requests
(64), packet length (256 KiB), read/write length (128 KiB) and entries per directory reply (128). Every path is confined
beneath its root: on Linux, `openat2` with `RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS` enforces containment in the kernel
(falling back on `ENOSYS`); on Android, `openat2` is never called because Android's Zygote seccomp filter does not allowlist
it across versions and kills the process with `SIGSYS` rather than returning `ENOSYS`, so Android uses a step-by-step
`openat(..., O_NOFOLLOW | O_CLOEXEC)` walk from each root directory descriptor with bounded in-root symlink expansion. When
the computer asks to open a phone's files (`BrowseWanted`), the phone checks `Power::BrowseFiles` and dials back a sealed
stream (`Purpose::Browse`) on demand, keeping no handles or server threads while idle; revoking `BrowseFiles`, forgetting the
device or closing the line tears down active browse streams at once. Browse streams carry normal TCP buffering without the
word line's DSCP AF41 mark or 64 KiB cap, so words keep passing file reads by. The capability is advertised via
`FEATURE_BROWSE_FILES` in the handshake without changing `Kept` format, so older phones and computers keep working unchanged.

Measured on a Ryzen desktop, both sides in one process over the loopback, by the ignored tests of `tests/suite/measures.rs` and `vde-afar`'s `phone_tests.rs` in a release build:

| What | Measured |
| --- | --- |
| A file of 2 GiB, sealed, checked and written to memory | 0.8 to 1.2 GB/s, and 1.6 to 2.1 s of a core for each GB, both sides together |
| Phone browse over `vde-afar` FUSE (128 MiB read / write, 5000-file listing) | 612.7 MiB/s read, 552.0 MiB/s write, 30.1 ms to list 5000 files (beside 564.8 MiB/s tether transfer and 652.8 / 740.2 MiB/s, 43.1 ms for OpenSSH `sftp-server` FUSE) |
| From "the network is back" to a line that speaks | half within 2 ms, the longest of 20 took 13 ms |
| The same in front, if nobody says that it is back | half within 0.2 s, the longest 0.44 s |
| A word on a line of 100 Mbit/s that a file fills | half within 0.2 ms, nine of ten within 0.9 ms, the longest 2.5 ms |
| A move of the pointer | half within 21 µs |
| An idle line | 40 bytes a beat with its answer: 29 kB an hour in front, 0.3 kB behind, before the headers of TCP and IP |

### The part of the session

`vde-phones` is the replaceable session part that runs `Computer` of `vde-tether` for paired phones, laptops and PCs, switched like the others in `[session] without` (`SessionPart::Phones`, Settings → Startup apps).

**Nothing runs when nobody is paired.** When no device is known and no pairing code is shown, `vde-phones` opens no TCP or UDP socket, announces nothing over mDNS, does not watch the clipboard, and sleeps on `poll` without wake-ups. `Computer` starts only when a device is known or a code is shown, and stops again if the last device is forgotten or a code ends with no devices paired. While the screen is locked the process keeps running so files and links can arrive, while outgoing clipboard sync pauses (`VDE_OPEN_WHILE_THERE_IS`); when the session ends it stops `Computer` and leaves the network.

**The control line** (`vde-phones-client`) is a Unix stream socket at `$XDG_RUNTIME_DIR/vde-phones` (`0600`) shared by Settings, Files, `vde-afar` and the panel. A private socket was chosen over a name on the session bus so GUI crates need no D-Bus client for it, it matches `vde-clipboard` and `vde-secrets`, and `vde-phones` checks every caller directly with `SO_PEERCRED` (`uid` and `vde-kin` session membership, refusing sandboxed programs, which also have no access to the socket). Each message is a 4-byte little-endian length, a 1-byte version (`1`), and typed JSON, capped at 256 KiB; unknown versions, malformed frames, oversized frames, and callers that drop mid-write are rejected without blocking the listener or any other client. `Request::OpenFiles` asks `vde-phones` to open a sealed browse stream for a device without blocking the core thread and returns `Reply::FilesOpened` with the stream's Unix socket file descriptor attached via `SCM_RIGHTS` (`CMSG_CLOEXEC`, through `rustix`). In `vde-panel`, `QuickTile::Phone` watches the line on a sleeping thread (`Client::watch_until_gone` plus `inotify` on the socket's folder to reconnect when `vde-phones` restarts; a line that ends while the socket is still there is tried again at most four times, a quarter of a second apart, before it sleeps), appears only when at least one phone or tablet is paired (near first, then last used), and opens a page in quick settings listing every phone with its battery, "Send files…" (via `vde-work::Choosing`), "Ring", and Settings.

**What is kept.** State lives in `$XDG_STATE_HOME/vde/phones` (`0700`) in two `0600` files replaced whole by writing a sibling temporary file, calling `sync_all`, renaming, and syncing the directory: `kept` (the `vde-tether` store with the computer's private key and paired devices) and `state.json` (custom device names, per-device outgoing clipboard switches, which devices have had a first file accepted, and undelivered outgoing links and file transfers). Undelivered links and transfers are kept for seven days and offered again under their old `TransferId` after a restart; clipboard text, battery readings and phone notices (with their pictures and answers) are never written to disk or logged. If `kept` or `state.json` is damaged at startup, it is moved aside (`*.damaged`) and reported via a notice and in Settings rather than discarded silently.

**Files, links, clipboard and foreign text.** Incoming files land in `XDG_DOWNLOAD_DIR` via `IntoFolder` (hidden staging folder swept on startup, atomic move, never overwriting), after checking that free space leaves at least a 256 MiB reserve. The first file from a new device asks with a notice (`Accept` / `Refuse`); later ones from a device allowed to send files arrive with a progress notice (`Cancel`) and finish with `Show` and (only for non-programs) `Open`. Incoming links accept only `http` and `https`, show the full address in a notice with `Open`, and are never opened automatically. Clipboard sync is plain text only, at most 1 MiB, off in both directions by default with a switch for each direction; it skips passwords (`x-kde-passwordManagerHint` and secret/cut marks), pauses while locked, and suppresses echoes. Every name and string arriving from another device is stripped of control characters and BiDi/direction marks and cut to length before being shown.

**Phone notices.** A `Notice` from a device allowed `ShowNotices` is posted over `org.freedesktop.Notifications` on an outbound worker thread (bounded to 256 coalesced operations, evicting only the oldest phone notice and never a `Close` or persistent notice, so the core thread never waits on a slow, absent or restarting notification service). The sender name is `<app> · <device>`, so `vde-notifications` groups by phone app alongside local programs; urgency is always normal so Do Not Disturb applies, and bodies are escaped as plain text so markup or links never run or open. A later `Notice` with the same key replaces in place without a new sound or banner (`suppress-sound` and `x-vde-tray`) unless it is not silent and carries a newer `posted_at_ms`; `NoticeEnded` closes it without looping back. Replies use `inline-reply` (`x-kde-reply-placeholder-text`, `NotificationReplied`), and presses, answers and dismissals go back once only while `ActOnNotices` is allowed on both sides. Pictures from the phone (at most 512 KiB on the wire) are decoded off the core thread through `vde-picture::makes_pictures` into at most 256 × 256 RGBA (`image-data`), cached in memory up to 64 pictures (at most 16 decodes queued), falling back to the `phone` icon. Secret notices (`is_secret`) never reach the notification bus while the screen is locked (watched by event over `vde_windows_v1` via `OpenWindows::watched`, with zero polling while idle), are withdrawn if the screen locks, and appear only after unlock if still active. On Android, `NoticeBridge` holds back newly posted notices while the phone's screen is interactive and unlocked, while still sending updates to already-mirrored notices and silent re-announcements on a fresh line. Each device is bounded to 32 active notices and 20 notification updates per 10 seconds (newest win, oldest evicted). A broken line leaves notices where they are; on a fresh reconnect (`Near { is_fresh: true }`), notices not re-announced within 2 seconds are closed, and forgetting a device or revoking `ShowNotices` closes all of its notices immediately.

**Steering, keyboard and talk remote.** `vde-phones` plays `PointerMove`, `PointerButton`, `Scroll`, `KeyPress` and `Typed` from a device allowed `Steer` through `vde_remote_v1` (`KEYBOARD | POINTER`), opening that door only while a phone is actively steering so the panel shows the remote-control indicator and lets the person end it. All lock, login, password-field and desktop-question gates come from the compositor's `vde_remote_v1` implementation alone. `PointerMove` and `Scroll` carry signed `1/256` logical pixels (matching `wl_fixed_t`, clamped to ±16384 and ±2000 logical pixels), `PointerButton` carries evdev button codes (`0x110`–`0x117`), `KeyPress` carries evdev keycodes (`1`–`255`), and `Typed` plays characters via `vde_remote_v1::symbol` (with `\n` as Enter and `\t` as Tab). Incoming steering words coalesce directly off the tether callback into a bounded queue (`SteerHub`, hard cap of 512 entries and 16 KiB of queued text), summing consecutive moves and scrolls and folding repeated key press+release taps into counted entries without reordering discrete actions, and sending the next batch only once `CaughtUp` arrives. Movement and scrolling older than 100 ms are dropped; presses and typed text stay up to 1 s, are never evicted for movement, keep each key press paired with its release, and when the hard entry or byte cap is reached incoming motion or new presses/text are dropped while releases of held buttons and keys are always kept. Everything held is released (`LetGo`) and `vde_remote_v1` is closed when the line breaks, after 3 s of silence, when `Steer` is revoked or the device is forgotten, or when the person ends remote control from the desktop (`Ended`, which immediately removes `Steer` under the same lock, persists the revocation in `state.json`, and updates `vde-tether`). While a close is in progress `SteerHub` refuses new words and verifies allowance again before opening `vde_remote_v1`. One phone steers at a time: a second phone's steering words are ignored while the first holds any button/key or spoke within 500 ms, and hand over cleanly once the first is idle. `vde_remote_v1` carries smooth scrolling (`scroll` / `scroll_ends`) and no pointer gestures (nor does `vde-tether`), so three-finger swipes on the phone send VDE's shortcuts (`Ctrl+Super+Right`, `Ctrl+Super+Left`, `Super+Tab`).

**Media and calls.** `vde-phones` bridges media in both directions over MPRIS on a dedicated D-Bus worker thread (`media.rs`) so the core thread never waits on the bus. Each player reported by a near phone allowed `ShowPlaying` is exported on the session bus as `org.mpris.MediaPlayer2.vde_phone_<prefix>_<slot>` with identity `<app> · <device>`, cleaned strings, cover art decoded off the core thread via `vde-picture` (at most 256 × 256 PNG, cached up to 32 files and 8 pending decodes in a private `0700` runtime folder removed when the service stops), position, length, and capabilities; MPRIS orders go back as `PlayerOrder` when the phone allows `ControlPlaying`. Each phone is bounded to 8 exported players (oldest evicted) and 40 updates per 10 seconds, and exported players end on `PlayingEnded`, when the line breaks (`Away`, after `vde-tether`'s grace), or immediately when `ShowPlaying` is revoked or the device is forgotten. In the other direction, `vde-phones` watches local MPRIS players (only while paired devices exist, always ignoring `org.mpris.MediaPlayer2.vde_phone_*` so phone players are never echoed back), sends the playing or most recently played players (at most 4) at most once per second per player and only on real changes, honors `[rest] shows-what-plays` while the screen is locked, and executes incoming `PlayerOrder` words only when `ControlPlaying` is allowed and only for a player it watches, so a phone can address no other name on the bus. When a phone allowed `PauseForCalls` sends `Call { is_on: true }` (`UntilNewer`), `vde-phones` pauses currently playing local players and resumes them on `Call { is_on: false }` only if they remained paused and untouched in the meantime; if the line breaks, `PauseForCalls` is revoked, or the device is forgotten during a call, the call state clears without resuming.

**Defaults after pairing, and why.**
- **Receive files** (`SendFiles`) — on: the first transfer from a device asks, files land only in Downloads without overwriting, a 256 MiB reserve prevents filling the disk, and executables are never offered an `Open` button.
- **Receive links** (`OpenLinks`) — on: only `http` and `https` are accepted, the full URL is shown in the notice, and nothing opens without a click.
- **Copy to this computer** (`SetClipboard`) and **Send your clipboard** — both off: clipboards carry passwords, codes and private text, so each direction must be turned on deliberately. In Settings, copying a pairing code marks it as a secret so `vde-clipboard` skips it, and clears it when the code ends if it still holds the clipboard.
- **Show notifications** (`ShowNotices`) and **Reply and dismiss notifications** (`ActOnNotices`) — on where the device reports having them, and hidden in Settings for PCs and laptops: matches the line's default, with secret notices kept off the lock screen and hostile text and pictures bounded.
- **Show battery** (`ShowBattery`) and **Ring this computer** (`Ring`) — on where the device reports having them, and hidden in Settings for devices that do not (such as a desktop PC): battery is read-only status and ringing is a harmless alert.
- **Show what is playing** (`ShowPlaying`), **Control media here** (`ControlPlaying`), and **Pause media during calls** (`PauseForCalls`) — on where the device reports having them (and migrated on once for devices paired before they existed), hidden in Settings for devices that do not advertise them: media status and controls are bounded and respect the lock screen's media setting.
- **Control this computer** (`Steer`) — off after pairing and shown in Settings only for devices that advertise `Steer`, because whoever steers can do everything the person at the computer can.
- **Browse phone files** (`BrowseFiles`) — off after pairing and controlled on the phone itself; the computer only sees whether the phone currently allows it (`Device::allows.browse_files`), and the phone refuses browse requests whenever its switch or system storage permission is off.

**Firewall.** Devices reach this computer on the local network over TCP port 23833 (announced over mDNS). `vde-phones` does not change host firewall rules; Settings → Phones and PCs tells the person that TCP port 23833 must be allowed if a firewall blocks incoming connections.

### The bridge to Kotlin and Swift

`phones/` is a Cargo workspace of its own with its own lock file, as the code UniFFI writes between the languages needs `unsafe`, which VDE forbids. Nobody writes any there by hand, and a test
holds that. It has four crates: `bridge`, which the apps are built on, `uniffi-bindgen`, which writes the Kotlin and the Swift, [`a-computer`](#a-computer-to-try-an-app-against), and
[`a-phone`](#on-windows). `cargo xtask check` checks it with the rest, and `cargo xtask phones` checks it alone.

| Command | What it lays, and where |
| --- | --- |
| `cargo xtask phones-android` | `phones/target/android`: `jniLibs/<abi>/libvde_bridge.so` for `arm64-v8a` and `x86_64`, and `kotlin/`, for Android 10 and later. It takes the newest NDK of the SDK that `ANDROID_HOME` names, or of `~/Android/Sdk` |
| `cargo xtask phones-android-app` | runs `phones-android`, then runs the Android unit tests, lint and builds `phones/android/app/build/outputs/apk/debug/app-debug.apk` |
| `cargo xtask phones-ios` | `phones/target/ios`: `VdeBridgeFFI.xcframework` for iPhones and the simulator of a Mac with Apple's chip, and `swift/VdeBridge.swift`, for iOS 17 and later. It needs a Mac with Xcode |

None of it is committed: the build of each app runs its command first. Both set the flags of the compiler themselves, as those of this repository name the processor of a PC. The bindings are read from
a debug build for the machine at hand, as what is handed on is stripped of what UniFFI reads. The package in Kotlin is `vde.bridge`, and its app needs `net.java.dev.jna:jna` as an `aar` and
`androidx.annotation`. The module in Swift is `VdeBridge`.

**Files go by descriptors, not by paths.** Android hands an app a descriptor of a document and no path, so `Basket.add_open` takes one, and so does `Hand.put` for a file that arrives. The bridge
makes a copy of it, so the app closes its own as soon as the call is over. It has to be a plain file that can be gone back in, opened for reading and writing where a file arrives. Where there are paths, as on iOS,
`add_path` and `accept_into` do all of it.

**Errors are kinds, never sentences.** Each app says them in its own words and languages. `NotAllowed` names the `Power` that is missing and `NoRoom` the bytes.

**Nothing waits for the network, but some of it for the disk.** `start`, `on_an_errand`, `stop`, `add_path` and `accept_into` belong on a thread behind the window. `PhoneListener.happened`,
the store and `FileTaker` are called on threads of the engine, one event after another: hand on to the window what it has to show and return.

| `Phone` | What it is for |
| --- | --- |
| `start(settings, store, listener)` | the phone begins, with the key it has or a new one. One at a time for each store |
| `on_an_errand(settings, store, listener)` | the same phone in a second process, for a share sheet. It saves nothing and needs a phone that began once |
| `stop()` | says goodbye and ends; it cannot be begun again, a new one is started |
| `pair(code)`, `call_pairing_off()` | with the text of the code. The answer is `Paired` or `NotPaired` |
| `computers()`, `is_near(computer)`, `forget(computer)` | who is known |
| `allow(computer, powers)`, `rename(name)` | what the computer may do here, and what the phone is called |
| `attend(Front, Behind or Resting)` | how quickly it comes back and how often it asks whether the line still holds. `Resting` hangs up, for an iPhone about to be frozen |
| `look_up()` | the network changed or the phone woke up: try at once |
| `reach(computer)` | call this one now, for an errand that has nothing to tell yet |
| `found(service, addresses)`, `lost(service)` | what Bonjour or `NsdManager` found under `service_type()`: the name of the service, and each address as `192.168.1.4:23833` or `[fe80::1%3]:23833` |
| `add_place(computer, typed)` | an address that was typed, such as one in a VPN |
| `tell(computer, word)`, `tell_many(computer, words)` | says one `Word` or a batch in order. `Away` is refused only for what makes no sense later, such as the pointer and a press on a button |
| `send(computer, basket, as, again)` | offers files and returns the id of the transfer. `again` is the id of one that broke off, which then goes on |
| `accept_into(transfer, folder)`, `accept_with(transfer, taker)`, `refuse(transfer, why)` | the answers to `Offered` |
| `call_off(transfer)` | ends one, whoever began it |
| `keep_picture(bytes)`, `picture(id)` | a picture is kept under its hash, named in a notice or a song, and fetched by the other side if it has none of that hash |
| `set_browse_host(host)` | registers the app's `BrowseHost` returning storage roots and receiving path-change callbacks when a computer browses files |

| `PhoneEvent` | What an app does |
| --- | --- |
| `Paired`, `NotPaired { why }` | shows it. `why` tells a code that is over from a computer that cannot be reached |
| `Near { is_fresh }`, `Away` | if fresh, tells its state anew. `Away` comes 1.5 s after the line broke, and not at all if it is back by then |
| `Changed { computer }` | the computer has another name, or allows something else |
| `ForgottenBy` | the computer forgot this phone, and it is known no more |
| `Told { word }` | does what the word says; only what the person allowed comes this far |
| `Offered { offer }` | takes or refuses it. Nothing is carried before |
| `Carried { bytes, of_bytes }`, `TransferEnded { how }` | shows how far it is, a few times a second, and how it ended |
| `PictureArrived`, `PictureMissed` | draws it; or keeps it again with `keep_picture` and says the notice once more |
| `NotSaved` | the store failed, so what was learnt is lost with the process |

- **On Android** a service in front keeps the `Phone`. Where the Wi-Fi has no way to the Internet, the process has to be bound to it (`bindProcessToNetwork`), or Android sends the calls
  over the mobile network. `searches_by_itself` lets the engine look over mDNS; where a maker's phone hears nothing so, `NsdManager` and `found` do. The store is a file sealed by a key of the Keystore.
  `FileTaker` opens one document after another and goes on with a file after a break as long as the process lives.
- **On iOS** `searches_by_itself` stays off, `Info.plist` names `_vde-phone._tcp` under `NSBonjourServices` and says what the local network is for. The app calls `attend(Resting)` as it is
  put behind, and `attend(Front)` and `look_up()` as it is back. The store is an item of the Keychain in a group that the share sheet shares; the sheet opens an errand, and a file that it had no time
  for is laid into the folder both share and offered by the app under the same id.
- **Both** register the scheme `vde-phone`, so a camera opens the app, and give the whole text to `pair`. `read_code` says whose code it is before.

### A computer to try an app against

`a-computer` is the computer's side of the line as a program without a window. It reads an order a line and says one thing a line, so the tests of an app can work it:

```sh
cargo run --manifest-path phones/Cargo.toml -p a-computer -- --place 10.0.2.2 --place 127.0.0.1
```

`--place` is where the code sends the phone: `10.0.2.2` is this machine for an Android emulator, and the simulator of a Mac shares the machine's own addresses. `invite` answers `code VDE-PHONE:…`, which the
test gives to `pair`. Then `clipboard hello` copies something here, `notice mail-1 Ada|See you at eight?` shows a notice, `playing A song|A band` plays, `send /some/file` sends, and files that arrive are laid into
the folder named by `--into`. `echo yes` copies back what the phone copied. `go-away` hangs up and stops listening and `come-back` is the same computer again; killing it and starting it
with the same `--keep` and `--port` is a computer that lost its power. What the phone says comes out as lines such as `near`, `clipboard …`, `answered mail-1 2 Yes` and `arrived …`, and an order
that could not be done as `failed …`. `--help` lists all of both ([usage.txt](../phones/a-computer/src/usage.txt)). The tests in `phones/a-computer/tests` work it in the same way, with the bridge as the phone.

### The app for Android

`phones/android` (`org.vde.phone`) is written in Kotlin with Jetpack Compose and Material 3 Expressive, taking its colours from the phone on Android 12 and later and using the drawing's green and clay palettes on Android 10 and 11. It sets `minSdk` to 29 — matching `LOWEST_ANDROID` of `phones-android`, `MediaStore.Downloads` without storage permission and `connectedDevice` foreground services — and targets API 37 (compiled against `37.2`) so `ACCESS_LOCAL_NETWORK` is asked for with its reason before reaching the network.

- **Keys and state.** `KeystoreStore` seals every write from `PhoneStore` with an AES-256-GCM key held in `AndroidKeyStore`, writes through `AtomicSealedFile` (`fsync` + atomic rename, failing rather than overwriting in place) and wipes temporary plaintext buffers immediately. If loading fails after a lost key or restore, the unreadable file is cleared and the app starts fresh with a notice rather than crashing or looping.
- **Boundaries of exported surfaces.** A `vde-phone:` link opened from outside is scrubbed from the `Intent` at once and shown in an explicit confirmation screen (`ExternalPairScreen`, `FLAG_SECURE`, `filterTouchesWhenObscured` and obscured-touch rejection, a 500 ms tap guard, and standing questions never replaced by a second link) showing the computer's name and address decoded locally; nothing goes over the network until "Pair" is pressed. Notification actions that act on the computer or open internal views (`InternalActionActivity`, `NotificationActionReceiver`) are unexported, and `MainActivity` ignores extras from outside. `ShareActivity` accepts only `content://` URIs from authorities outside our package, verifies sender read rights and that the opened file descriptor does not resolve inside our data directory, and bounds file count, total bytes and text length. Release builds are unsigned by default; `-PvdeSignReleaseWithDebug=true` opts into debug signing for tests and CI.
- **Line and discovery.** `PhoneService` runs as a `connectedDevice` foreground service, binds the process to a Wi-Fi network without Internet when needed, calls `look_up` on network changes and feeds `NsdManager` results to `found` and `lost`. `BootReceiver` starts it again after boot when paired state exists, catching Android's background-start restrictions.
- **Waiting queue and files.** `OutboxStorage` keeps unsent links, clipboard texts and staged files for seven days along with each transfer's id, so an interrupted or paused transfer resumes under the same id even after the app is killed. Incoming files stream straight into `MediaStore.Downloads` through `MediaStoreFileTaker` with `IS_PENDING`, sanitized by `IncomingNames` so names never leave Downloads or overwrite an existing file, without loading large files into memory.
- **Browsing files from a computer.** Off by default after pairing. Switching on "Browse files from your computer" for a computer checks "All files access" (`MANAGE_EXTERNAL_STORAGE` on Android 11+, `WRITE_EXTERNAL_STORAGE` on Android 10), explains why in `PermissionRationaleScreen`, and opens the system page when needed; granting it enables `BrowseFiles` for that computer, and losing the permission immediately revokes `BrowseFiles` across all computers. `AndroidBrowseHost` exposes Internal storage and mounted removable SD cards via `StorageManager`, hides `Android/data` and `Android/obb`, and calls `MediaScannerConnection.scanFile` whenever a file is written, renamed or deleted so the gallery stays current.
- **Clipboard, media, calls, ringing and notices.** `ClipboardTileService` opens a brief focused trampoline activity to read the clipboard within Android's background rules. `MediaBridge` publishes the computer's player as a local `MediaSession` and forwards active phone sessions and `PlayerOrdered` commands back once notification access is allowed. `CallBridge` watches `AudioManager.addOnModeChangedListener` on Android 12+ (API 31) without requesting any telephone permission and sends `Word.Call` when ringing or in a call, controlled by "Pause media during calls" (default on; older Android versions leave the switch out and say so in settings). `PhoneRinger` plays a bundled alarm-stream sound and vibrates even while silent, with a stop action in the app and notification. `NoticeBridge` and `VdeNotificationListenerService` mirror, answer (via `RemoteInput`) and dismiss notices in both directions only after notification access is granted.
- **Touchpad, keyboard and talk remote.** `TouchpadEngine` (pure Kotlin, without Android imports) works in millimetres from `xdpi`/`ydpi` using all historical points of each `MotionEvent`, applies a libinput-style speed curve with a persisted speed setting, ignores palms and touches starting at the left/right edges, and handles one-, two- and three-finger taps, tap-and-hold drags, two-finger scrolling with kinetic run-out across staggered Android finger liftoffs, and three-finger desktop swipes (`Ctrl+Super+Right`, `Ctrl+Super+Left`, `Super+Tab`). `NoLearningInputView` and `SyncedKeyboardHost` drive the phone's own keyboard with `IME_FLAG_NO_PERSONALIZED_LEARNING`, keep the editor buffer and session state synchronized in one place across >128-code-point trimming, shortcuts, and caret-moving clicks/arrows (`restartInput`), diff composed text and autocorrections by Unicode code point (sending Backspaces and the replacement text in bounded bursts), provide a modifier and navigation key bar above the keyboard with keepalive while modifiers or drags are held, hide the soft keyboard on leave, log and persist nothing typed, and release all held buttons and modifiers when leaving or going behind (`onStop`). `PresentationScreen` provides large haptic Next, Previous, Black screen (`B`), Begin from here (`Shift+F5`) and End (`Esc`) buttons, a running talk clock, optional volume-key stepping, and holds `FLAG_KEEP_SCREEN_ON` only while that page is shown. Under TalkBack touch exploration, the touchpad page explains plainly that raw gestures cannot run and offers explicit click, scroll, keyboard and talk-remote buttons, with accessible names on all controls.

### On Windows

Another PC running Windows talks to VDE in the role of `Phone`, built from the same `vde-tether` crate with no `unsafe` code of its own (system calls go through `std::os::windows`, `rustix`, `winsafe`, and `if-addrs`). What differs by system lives in paired Unix and Windows modules (`carry/system`, `engine/line`, `engine/wires`).

- **Files that arrive.** `IntoFolder` marks the `.transfer.vde-part` folder with `FILE_ATTRIBUTE_HIDDEN` while the transfer is half there, checks free room with `GetDiskFreeSpaceExW` before accepting, and moves finished files and folders with `MoveFileW` (which refuses to overwrite an existing file or folder, so two transfers landing the same name at once cannot clobber each other). Paths approaching `MAX_PATH` are passed in extended-length `\\?\` form.
- **Names.** `safe_name` returns a name safe on every system: it replaces `< > : " | ? *` (stopping NTFS alternate data streams after `:`) along with slashes, control characters and bidi marks, trims trailing dots and spaces, and prefixes reserved DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `COM1`–`COM9`, `COM¹`–`COM³`, `LPT1`–`LPT9`, `LPT¹`–`LPT³`, including with endings or trailing spaces before a dot) with `_`. Within a transfer on Windows—or on Linux when `IntoFolder` lands on a FAT, exFAT, NTFS or SMB/CIFS filesystem—names that differ only by case are numbered so none overwrites another, and deeply nested paths are shortened consistently for folders and their files. When `IntoFolder` lands on a native Linux filesystem (ext4, btrfs, xfs, tmpfs and the like), names that only Windows forbids (such as `:` or `CON.txt`) stay as they are, while callers of `safe_name` directly (such as offer previews and the mobile bridge) always get the cross-platform name.
- **Files that are sent.** `gathered` skips both symbolic links and NTFS directory junctions (reparse points) inside a chosen folder so nothing is followed outside it, and checks that files can be opened before offering them. `ERROR_SHARING_VIOLATION` and `ERROR_LOCK_VIOLATION` are mapped to `io::ErrorKind::ResourceBusy` so files held open exclusively by another program are reported as such.
- **Sockets.** `TCP_NODELAY`, the 64 KiB send buffer on word lines, and TCP keepalives (`SO_KEEPALIVE`, `TCP_KEEPIDLE`, `TCP_KEEPINTVL`, `TCP_KEEPCNT`, Windows 10 1709 and later) are set just as on Linux. DSCP (`IP_TOS` / `IPV6_TCLASS`) is left out because Winsock ignores `IP_TOS` unless overridden in the registry, and `TCP_USER_TIMEOUT` has no counterpart here: dead lines are caught by TCP keepalives and the engine's own heartbeat and silence timers.
- **Finding the computer.** `wires.rs` lists non-loopback interfaces on Windows so `searching.rs` sends its mDNS query out every IPv4 card rather than only the single lowest-metric adapter (which is often a VPN or a virtual Hyper-V/WSL card). Multicast does not cross L3 VPNs, and Windows Defender Firewall on a network marked Public can drop unicast UDP replies from a host address after a multicast send to `224.0.0.251`; in both cases outbound TCP still reaches the computer by the addresses in the pairing code, its last-known addresses, or a typed `add_place`.
- **The key.** `Store` belongs to the app; on Windows the app seals `Kept` with DPAPI (`CryptProtectData` / `CryptUnprotectData`), bound to the signed-in user.
- **`a-phone`.** The command-line twin of `a-computer` in `phones/a-phone`, for both Linux and Windows: pairs by a code typed, piped in or passed with `--pair`, sends and takes files and links, and reports every event one line at a time ([usage.txt](../phones/a-phone/src/usage.txt)). The tests in `phones/a-phone/tests` pair it with `a-computer` over the loopback and exchange files both ways.

## Installed

Every program lies in `/usr/lib/vde` beside the others, since they find each other there; only `vde-session` is on the path.
`packaging` holds what the rest of a system reads: the entry of the login screen, that of the portal, the entries of the
two applications, the policy and `vde-session.target`, by which services of the person that belong to a graphical session
begin and end with it. `cargo xtask pack` puts all of that in place below a folder, and nothing else knows where it lies.
`vde-dm.service` lies there too and is off until somebody turns it on, and `vde-seats.service` comes and goes with it. `/etc/vde/protocols.toml` is the administrator's to write; VDE ships none. `setsid` and `setpriv` of util-linux have to be there.

Who sits at the machine opens a share without a password: `vde-helper` mounts it for that person alone, in a folder of
theirs, without devices and without programs that gain rights. Work in the folders of the system asks for one.

## Dependencies

Pure Rust, and few. What was chosen:

- **`ash`** loads the Vulkan loader while running. It and the driver are the only C reached.
- **`wayland-server`** and **`wayland-client`**, with their Rust backend: the wire format and nothing above it.
  libwayland is not linked. `wayland-protocols-misc`, of the same project, has the two protocols of input methods that
  no standard body publishes, and `wayland-protocols-plasma` the one by which programs made for KDE ask for a blur.
- **`drm`** and **`evdev`**: the kernel's own interfaces, without libdrm or libinput. **`input-linux`** calls `EVIOCSABS` for `vde-pads`, as `evdev` lacks it and calling the `ioctl` directly would take `unsafe`.
- **`kbvm`** reads the machine's XKB layouts and says what a key does, without libxkbcommon.
- **`png`**, **`zune-jpeg`**, **`gif`**, **`image-webp`** and **`resvg`** read pictures. An SVG reaches no other file.
- **`rqrr`** finds and reads a QR code in a picture, and **`qrcodegen`** makes one. Both are pure Rust.
- **`pulseaudio`** speaks the sound server's protocol, which PipeWire speaks too, without libpulse.
- **`lewton`** decodes the Ogg Vorbis of sound themes, without libvorbis. It is small and has no `unsafe`. The Opus that a program hands over is decoded by
  `opus-pure`, which films are written with too, and what has more than two channels is mixed for two ears.
- **`toml_edit`** changes the settings file and keeps what else is in it.
- **`jiff`** reads the system's time zones, for the clock.
- **`zbus`** speaks to logind and to the settings portal, to NetworkManager, and serves notifications, without libdbus or libsystemd.
- **`argon2`**, **`chacha20poly1305`**, **`sha2`** and **`hmac`** seal the keyring; **`aes`**, **`cbc`** and **`crypto-bigint`** speak the sealed line that
  `libsecret` asks for. **`vde-keeping`** also uses **`argon2`**, **`chacha20poly1305`**, **`blake3`** (`pure`), **`fastcdc`** and **`ruzstd`** (with `vde-packing`'s pure-Rust zstd encoder) for backups.
- **`p256`** checks the signatures of security keys and agrees on the secret their PINs are sent under. It is RustCrypto's and pure Rust.
- **`snow`** speaks Noise on the line to phones. Its own resolver stays unused: keys and ciphers come from **`curve25519-dalek`** and `chacha20poly1305` in
  `noise.rs` of `vde-tether`, which wipe what they hold. **`blake3`** checks the files, and **`smol`** carries the sockets.
- **`uniffi`**, in `phones/` alone, writes the Kotlin and the Swift over the Rust from the types themselves, without an interface kept by hand. **`filedescriptor`** makes the copy of a
  descriptor that an app hands over, as that takes `unsafe`.
- **`kwallet-parser`** reads KDE's wallets. It is of the authors of `oo7`, only reads, and has no `unsafe`.
- **`rustls`** encrypts downloads, with **`rustls-graviola`**: Rust and assembly in it, without a C compiler. It needs a processor with AVX2 and ADX, which x86 has
  since about 2014; on an older one HTTPS is refused with its own reason.
- **`h2`** speaks HTTP/2, over `tokio`'s traits for reading and writing alone: nothing of its runtime is built.
- **`roxmltree`** reads Metalink files.
- **`rustix`** for system calls and **`signal-hook`** for signals, both behind safe APIs.
- **`fuser`** speaks the kernel's side of FUSE, without libfuse. SFTP is spoken by `vde-afar` itself, and SSH by OpenSSH.
- **`i2cdev`** opens the wires a monitor is asked over, as that takes an `ioctl` no other crate here has without `unsafe`.

- **`cosmic-text`** lays text out and shapes letters, without fontconfig, FreeType or HarfBuzz. It is given only the
  faces in use, since it opens every one it knows for each weight asked for. Which are installed is written down
  in the person's cache and read anew once a folder of fonts or a setting of fontconfig has changed; a letter that
  a font lacks is looked for in the others by `vde-text`.

**`slangc`** compiles the shaders while VDE is built, and is no part of what is built.

The EDID, the colour conversions and the frame clock are VDE's own.

**`unsafe_code` is forbidden** in every crate but `vde-vk`. In `phones/` it is denied, and only what UniFFI generates lifts that for itself.

## Security

- `vde-dm` alone is root, and draws nothing. The greeter that does is unprivileged and only asks. Its unit takes from `vde-dm` all
  rights but reading the passwords, owning its socket and writing to the audit, all folders but its own, and all devices but the consoles it blanks, as root owns the
  drives even without a right. It may still ask systemd to begin anything, so this bounds its mistakes and not somebody who took it over. `/proc` stays open to it, as it
  looks there for who speaks to it.
- **The login screen can gain nothing by a program that runs as root**: its unit leaves it `CAP_SYS_NICE`, which the compositor's file gives, and `CAP_WAKE_ALARM`, which
  `pam_systemd` gives and `setpriv` takes away before anything of it runs. Neither it nor the change of a password leaves a core with what was typed. logind moves it into the
  scope of its session, so rules for a whole unit, such as devices and addresses, would not reach it, and only what a process hands on is set.
- **The parts of the shell have no units of their own.** They have to be children of the session in the same mounts to be known as its parts, and most of them
  start programs of the person, which would inherit what was taken, as `sudo` under `NoNewPrivileges`.
- **Only the password is checked by PAM's helper**: `unix_chkpwd` is PAM's helper and not PAM. What an administrator put into the `auth` part of PAM, such as a
  second factor or `pam_faillock`, is not asked, neither at the login screen nor by the lock. Whether the account may log in at all is, by systemd.
  That is meant so: libpam is C. A finger is asked of `fprintd` by VDE itself, see [A finger](#a-finger-in-place-of-the-password).
- `Login` starts a session only after a password, a key or a finger was granted, once for each grant; anything out of turn puts it
  back to the start.
- Every password in the desktop (login, lock, polkit, shares, drives, Wi-Fi and Bluetooth) is held in `Secret`
  from the field onward: wiped when used, replaced, closed or dropped, never written out by `Debug`, and never
  copied or cut out of the field. Buffers built from one for polkit's helper or over the pipe to `vde-helper`
  are `Zeroizing` and sized before they are filled.
- `vde-shell-v1` is offered only to processes the session started. The kernel says which process connected and who
  its parent is, and that must be the compositor's own parent. A program started by a part of the shell is none.

- **Whoever poses as a screen reader reads every window and presses its buttons**, as on other desktops: a program outside a sandbox needs
  only say on the session bus that one is wanted. So nothing is taken as hidden from it that the screen shows, except what is `hushed`, a
  secret field never tells its letters or their number, and the lock, the keyring and the windows of `vde-consent` are read
  and never worked over the bus.

- **The keys are told to a screen reader alone, and never those of a password.** Who asks over D-Bus must own
  `org.gnome.Orca.KeyboardMonitor`, which is all that KWin and Mutter ask, and must be the very process `vde-portal` began. Orca calls
  its own process `orca` and nothing more, so what it is cannot be read from it, and one begun by hand hears no keys. The compositor
  tells and keeps no key while the session is locked, which the login screen always is, while the field typed into says over
  `text-input` that it holds a password, PIN or other secret, as every secret field of the toolkit does, and on a surface that hides
  its keys, as every question of `vde-consent` does. It can only know what a program says: a prompt in a terminal or a field of an
  X11 program looks like any other. And as below, this holds no wall against a program without a sandbox.

- **A backup store is a stranger's.** Nothing in it is believed before its seal is opened, each seal is bound to the store, the kind and the name of its object, and even then `vde-keeping` bounds what it says: lengths, depth, entries, and what swells when it is unsqueezed.
  Restoring stays beneath its folder whatever a listing says. What who holds the store can still do is delete things or put back an older whole state, which [`BACKUP-FORMAT.md`](BACKUP-FORMAT.md) says plainly. `fuzz/fuzz_targets/keeping.rs` feeds every reader.

- **What a program says of its planes is checked before Vulkan hears of it**: how many there are, that they are of one
  layout and lie within their file, and for a film that no side is odd, that every row holds its pixels, that a linear luma
  and colour do not overlap, and that only its colour lies in another file. A program that lies is refused or cut off alone.

- **The port for phones answers nobody who does not know the computer's key.** That key lies in the code that is scanned and on the phones that scanned one, and the very first message is
  sealed to it, so to a stranger the port says nothing and hangs up. Before a caller proved who it is, it has 5 s, a kilobyte and one of 16 places, at most six of them
  for one address, and the oldest goes as another comes. After 100 failures in 10 s an address is not listened to for the rest of them. What a paired phone sends is
  bounded and checked as if it came from a stranger, as a phone can be lost; see [Phones](#phones).
- **The bridge keeps nothing itself.** The key of the phone goes to the store of the app in one piece, and no error or event carries it. Between the languages it is copied by the garbage collector of
  Kotlin and by `Data` of Swift, which wipe nothing; so the app seals it at once and keeps no copy.

### Who is offered what

**One table names every global** (`PROTOCOLS` in `vde-config`): its interface, a plain name, what it is for and what
kind it is. A test fails when the compositor offers one the table does not name, and a global the table does not name is
offered to VDE's own programs alone.

- *Needed*, and never turned off: what GTK, Qt, SDL, browsers without Xwayland and VDE's toolkit cannot start without
  (`wl_compositor`, `wl_subcompositor`, `wl_shm`, `zwp_linux_dmabuf_v1`, `xdg_wm_base`, `wl_seat`, `wl_output`,
  `wl_data_device_manager`), `vde_shell_v1`, and `wp_security_context_manager_v1`, without which a sandbox would come
  in by the ordinary door and gain rights.
- *Powers*, which a sandbox never has: pictures of the screen and of windows, the list of windows, the clipboard
  unasked, control of windows, steering the pointer, lying over the desktop, locking, arranging and darkening screens,
  desktops, being the input method, typing into programs as a keyboard would and a headset for virtual reality. An input method sees what is typed into
  text fields, so a person who uses none can keep it from every program.
- *Harmless*: all the rest, offered to everybody as long as nothing else is said.

**The person says it in the settings**, on the page "Security" or in the file. A word can only narrow: `everybody`,
`outside-sandboxes` or `nobody`. What is not named is as above, and no word gives a sandbox a power. Names that are not
known, and needed ones, stay in the file, do nothing and are warned about.

```toml
[protocols]
zwlr_layer_shell_v1 = "nobody"
zwp_primary_selection_device_manager_v1 = "outside-sandboxes"
```

**Each program has what it was allowed.** What a protocol lets a program do to others is a `Power` (`powers.rs` in
`vde-config`): the clipboard at any time, the list of windows, control of them, desktops, lying over the desktop, locking,
screens, being the input method, typing, clicking and a headset. Without a word of the person a program is refused them. Taking the
shortcuts of the desktop, holding the pointer and keeping the screen lit are usual: every program has them until it is
refused.

```toml
[powers]
unknown = "refused"

[powers.programs."/usr/bin/waybar"]
overlay = true
control-windows = false
```

- *Who it is* (`naming.rs` in `vde-kin`) is asked once, when it connects: a Flatpak by its name, what runs in another
  sandbox by what `security-context-v1` told of it, an AppImage by its file, a script by its own path and not by what runs
  it, everything else by `/proc/<pid>/exe`. The path of a script is what `vde-begin` noted on its scope, and only for the first process in it, whose number the
  scope bears in its name. So a script that gives itself another title keeps its name. What was noted counts only for a program in the mounts of who asks, and never for one
  whose words hold code. A runtime that runs the apps of others is no name for any of them (below). The name the keyring keeps by (`lasting_name_of`) is stricter: what was noted and what the script says must be the same, or it has none. One begun elsewhere, as from a terminal, is named by its own words, as the
  kernel keeps nothing else of it. A command given to an interpreter in words has no name and cannot be allowed.
  A program in mounts of its own that is no Flatpak has no name either, as any file there can be called anything. What was refused to the name it shows holds for it all the same, as does what
  was refused to the runtime it shares with others.
- *What it was refused by name it never sees*: the global is hidden from it for as long as it is connected, so that it does
  without, as it would on a desktop that has none. What nobody decided yet is shown, answered with nothing, and told
  to `vde-portal` over `vde_captures_v1`, once.
- *The person hears of it once*: `vde-portal` gathers for a moment what a program wanted, writes it down as refused and shows a
  quiet notice with "Allow", whose click leads to the settings. A clipboard that is refused looks empty and is not
  `finished`, as `wl-clipboard` falls over that.
- *Taken back* it ends at once what is running by it, as below. Allowed anew it counts from the next start of the program.
- *Who chose to be asked* (`unknown = "asked"`, `shell/wanting.rs`) is asked by `vde-consent` before a program that nobody decided about gets anything: once,
  until it closes, or always. The program waits meanwhile where its protocol lets it: a bar is told no size, a clipboard manager no selection, and the lists of
  windows, desktops and screens stay silent. What is typed is kept, up to 4096 strokes of a keyboard, and arrives once the question is gone; an input method
  is told that it is one, and a lock locks with the surfaces it made, only after the yes. Pointing cannot wait, so it is refused and a yes counts for the
  next try, as it does for a program that left before the answer.
  `vde-portal` makes one question of what a program wants at once, refuses for good after three noes, and asks about nothing for five minutes after five noes
  within one.
- *A headset is a power because it is sight of the screen*: the kernel counts who holds a lease as one who steers the card and hands it every picture that lies on
  a plane of it, those of the desktop too (`GETFB`), and no compositor can narrow that. It is asked about when a headset is wanted and not when a program only looks
  which there are. No sandbox gets one, so Steam from Flathub does not either, and Xwayland, which would hand it on to any X11 program without saying to whom, does
  only where every unknown program is allowed everything.
- VDE's own programs, run from the folder of the compositor, have every power that is offered at all without being asked about, and Xwayland has
  what is usual.

**What was said and used is shown and changed under Security.** A program is chosen there before it ever runs and given or refused each power; it is named
from its desktop file as `naming.rs` will name it once it runs, following the script of a shell to what it hands on to (`wrapper.rs`): by `exec` or as its last
command with the arguments it was given, through `env`, to an interpreter and its script, by a name on the path, and by variables and the script's own folder where the
script sets them plainly. A script with several ways on is followed only if all lead to the same program, and what cannot be known before it runs is not guessed: such a
script is named itself, and a program that is no script and begun by it has a name of its own once it asks. The compositor tells
`vde-portal` when a program was given a power (`used`), and the portal keeps the time beside that of the last look at the screen. Camera, microphone,
location, hanging up a wallpaper and running without a window are decided by `xdg-desktop-portal`, which keeps them in its `PermissionStore`, read and written
from Settings (`vde-status`, `permissions.rs`). It tells nobody when they were used. Of the microphone the panel knows it, as it hears who records
(`hearing.rs`), and writes the time down as that begins and as it ends. Who records is named by the process the kernel told PipeWire of, and by what a
program says of itself only where its file bears that out. The switch for notifications is that of their own page, for every name the program notifies by.

**A question of VDE's own is above everything** (`shell/asking.rs`, `vde_asking_v1`, offered to VDE's programs alone). Its surface lies over every layer
any program puts up and has the keys. For 400 ms after it appears, and again when the lock opens, it takes no press and no key but Escape, and each one
turned away has it wait for 250 ms more, 900 ms at most in all, so that what was meant for something else does not answer it. While one is there, what programs that may already type and point do goes nowhere, so that no program answers for the person. Dialogs that
ask for a password are not questions in this sense, as an on-screen keyboard has to type into them.

**The administrator says it in `/etc/vde/protocols.toml`**, in the same words, and the stricter of the two holds. It is
watched like the settings.

```toml
[protocols]
ext_data_control_manager_v1 = "nobody"
zwlr_data_control_manager_v1 = "nobody"
ext_image_copy_capture_manager_v1 = "nobody"
zwlr_screencopy_manager_v1 = "nobody"
wp_viewporter = "outside-sandboxes"
```

Pictures and the clipboard are each reached over a newer and an older protocol, so both are named. What is offered to nobody no program can be
allowed, and the settings say who decided that.

Where there is no file there are no rules. It counts only if it and its folder belong to root and nobody else may write
to them. If it is there and cannot be read, parsed or trusted, or names anything beside `[protocols]`, every power is
kept from everybody but VDE's own, and the log and the settings say so. Where it lies is never taken from the
environment.

**VDE's own keep everything** but sight of the screens: the parts of the shell, and the programs they start, such as `vde-cast`, `vde-shot` and
the windows of `vde-settings` that ask over the screens; `vde_film_frames_v1`, `vde_regions_v1` and `vde_film_colours_v1` are offered to
them alone. The compositor knows such a helper by the kernel's word alone
(`session.rs`). Every process from it up to the session must run a program from the folder the compositor runs from
(`/proc/<pid>/exe`), in the compositor's mounts, so that no other file can be put in that place. Each is held by a pidfd
while it is looked at, and looked at again afterwards. A process that made itself unreadable, as one does once a
password was typed into it, cannot be looked at: a child of the session is a part all the same, and one further down
counts only if it was seen to be ours before.

**A helper sees a screen or a window only with a pass** (`shell/passes.rs`, `vde_passes_v1`). The part that starts it makes the pass, for all there is or
for what was chosen, and hands its key over in `VDE_PASS`. The first process that enters with the key is the only one, and the pass ends once it is gone. Who entered may make
passes of its own for no more than it was let in to: `vde-shot` sees everything while one chooses, and `vde-film` only what is filmed. The preview of
`vde-consent` is let in to what is offered and `vde-cast` to what was shared. A pass for a region holds for it and for what lies in it, never for its screen or for more; one for
a screen holds for its regions. A helper without a pass is refused at once and nobody is asked.

**Nothing that lost its parent becomes a part or a helper.** `vde-session` takes no orphans in, even where what started
it did, and what is started for the person is made an orphan on purpose. `vde-shot` therefore becomes the keeper of
its clipboard where a part began it, and stays until that has been let in where nobody did. The window that marks a picture, opened from Files or another program,
is an ordinary program: where it is not offered the clipboard at any time, it copies as any window does (`copy_a_picture` of the toolkit).

**A change holds at once.** Each switchable protocol has a global of its own for programs, one for sandboxes and one for
VDE, which never goes. What is refused is announced as removed, and what is allowed again as new. A removed global is
kept for ten seconds, so that a program which binds it just then is not cut off; a power bound that late answers as
one taken back does. Who holds a power already gets no further: capture sessions are stopped and waiting frames fail, layer surfaces are closed, clipboard devices and lists of
windows are finished, the desktops are removed, the arranging of screens and the control of windows are finished, a headset is taken back, a steered
pointer lets go of its buttons and rests, and the hold on a screen's light fails. A new request for any of them
is answered the same way. A lock that holds the session stays. What is harmless counts for who binds from then on; who
has it keeps it.

**No program uses up what the others need** (`tally.rs`). A surface, and a file that holds a picture, counts for who made it until it is given back; the
compositor raises `RLIMIT_NOFILE` to its hard limit (`allow_many_files` in `serve.rs`), and one program may hold 4096 surfaces, 4096 files of them (including
planes of a dma-buf), 1024 dma-buf parameter objects, 1024 sessions of capture (including the pointer's) or of kept windows, 4096 waiting presentation
feedbacks and 4096 frame callbacks, 65536 steps of regions, 1024 icons with 128 MiB of pictures and 64 doors for sandboxes, Xwayland eight times that. Surfaces
share the steps of a region until it is changed, and then each copy counts. Chains of popups stop at 32 deep, as subsurfaces do (`popup.rs`), and popups are
looked up by their surface while keeping their order. Of the frames a surface drew and nobody saw, all but the
newest few are told as done, so a program that draws by a clock of its own while it is hidden is never cut off for it. Who goes beyond, or lets a thousand pictures of one surface wait, is cut off alone. What is told to a
program that is busy is kept for it, up to 1 MiB, so that a mouse that moves over a program which hangs for a moment does not end it, and one that is known
not to answer is told no more of the mouse.

**No program holds the others up by never pausing** (`Wayland::hear`). Programs are heard in rounds, 4 KiB of each in a round, for a millisecond of a turn or one round; what
is left waits for the next turn. Input and what the screens have shown are heard before them, so a program that floods the compositor makes the pointer, a
key and a frame late by that share and not by as long as it likes. The published `wayland-backend` hears one program out before the next, offers no
way to stop it, and keeps unconsumed incoming file descriptors in `in_fds` without limit, so `vendor/wayland-backend` is version 0.3.17 with that changed in
`common_poll.rs`, `client.rs` and `socket.rs` (`MAX_FDS_IN = 1024`, matching libwayland's 4 KiB ring of incoming files, clearing them and ending the
connection past it), without the parts that bind `libwayland`. Nothing else in it is ours, and its comments stay.

**Only the portal is believed when it speaks for a program.** `vde-portal` and `vde-secrets` answer `xdg-desktop-portal`, which asked the person or knows
the sandbox. Anybody on the bus can call them as well and claim that a picture was allowed, that a screen was shared before, or to be another Flatpak. So
pictures, films, keys heard everywhere (and opening their settings), notifications, monitoring or beginning with the session, reading which apps run, closing
requests and sessions, and the secret of a sandbox are given only to a process that runs root's own
`xdg-desktop-portal` (`is_the_portal` in `vde-kin`), which lies where a distribution installs it (`/usr/lib`, `/usr/libexec` or a package of Nix) and
sees the same mounts as who asks, as a program can give itself mounts in which any file has that name. A unit that was given mounts of its own, as by
`PrivateTmp`, is therefore not believed; the units of the distributions have none. What only puts a question to the person is answered for everybody. A button of a notice of
`vde-portal` is believed only from the service that shows the notice, and what keeps the screen lit is ended only by who has it.
Programs whose name is not known are asked about the screen one connection at a time (`Subject::Unknown`), keyed by the compositor's request number;
answers, refusals and the refusal count apply to that one alone, nothing is kept for it after it leaves, and the question still says the program is unknown.

**This is no wall against a program without a sandbox.** It runs as the person and can do what the person can, such as
starting VDE's own programs or changing the settings. The table keeps honest programs within bounds, and sandboxes out.
