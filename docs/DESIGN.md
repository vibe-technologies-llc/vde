# How VDE looks, moves and speaks

This is what every surface of VDE keeps to: the panel, menus, dialogs, notifications, settings and each program of its own. It is written for
whoever adds one, a person or an agent. [ARCHITECTURE.md](ARCHITECTURE.md) says how it is built. The numbers here are those in the code. Where
the two differ, the code is right and this file is to be mended in the same change.

`cargo run -p vde-toolkit --example gallery` shows every element there is.

## In one breath

A calm, dark, dense desktop. Flat surfaces a shade apart, one accent, thin outlined icons, small bold titles over quieter second lines.
Nothing decorates. Colour means something, movement says where a thing came from, and what looks alike behaves alike.

## Ten rules

1. **Answer first.** What is pressed changes in the next frame. No surface waits for a disk, a program or the network to be drawn: it opens
   with what is known and fills in.
2. **Use what exists.** An element of `vde-toolkit` before a new one, a part it already has before a second one of the same kind. Two things
   that do the same look the same everywhere.
3. **One accent, used little.** For what is chosen, what is on, the one main button and where the keys go. Never for decoration.
4. **Depth is a shade, not a line.** Blocks are told apart by their ground. A line is drawn only between a head or foot and what scrolls, round the
   page that lies beside a sidebar, and round what floats.
5. **Compact, never cramped.** Rows are 34 high, bars are slim, and what is empty is left out, not shown greyed or with a dash.
6. **Everything fits.** Long names end in "…", long lists scroll inside their card, and nothing is cut off, laid over something else or
   pushed out of its card. Try it with a very long name, a name in another script and text at 1.5 times its size.
7. **What moves comes from where it belongs** and goes back there. It never follows the pointer.
8. **Settings hang by the thing they change**, or lie on a page of their own. They are never piled into one long drop-down.
9. **Plain words, real names.** Say "Inter", not "the usual one"; "Wi-Fi is off", not "Interface disabled".
10. **Dark, light, any accent, any size.** A design is done when it holds in all of them.

## Colour

Nothing is painted with a colour written in the code. A surface takes its colours from `Wear`, which works them out from the theme and the accent and
keeps every text legible.

| In `Wear` | For |
| --- | --- |
| `floor` | what lies beneath cards |
| `ground` | the page of a window, a card that floats |
| `bar` | title bars, the panel, a head or foot |
| `raised` | a menu, a hint, a block on the ground, a field, a tile that is off |
| `lifted` | a quiet button on a card or a menu, what lies on `raised` |
| `line` | the outline of what floats, the few lines there are |
| `text` | what is read first |
| `faint` | second lines, labels, icons at rest |
| `dim` | what is there and hardly matters, such as a hidden file |
| `accent` | a filled button, a switch that is on, the filled part of a slider |
| `accent_ink` | text and icons in the accent, the ring round what has the keys |
| `on_accent` | text and icons on the accent |
| `danger`, `warning`, `success`, `info` | only for what they say |

The usual theme, for a drawing made outside the program:

| | Ground | Text | Faint | Accent | Danger | Warning | Success |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Dark | `#0f0f11` | `#dcdce0` | `#6e6e7a` | `#c4a7e7` | `#e5737f` | `#e0b872` | `#8fc98b` |
| Light | `#fafafb` | `#26262b` | `#55555f` | `#7a4fb5` | `#b3303f` | `#8a5d00` | `#2f7a34` |

`bar`, `raised`, `lifted` and `line` are the ground mixed with 3.5, 8, 14 and 16 % of the text.

States are mixed from these too:

- **Pointed at:** the ground under it with a little of `raised`, at least 5.5 and as a rule 7 % of the text. Never an outline.
- **Held down:** what is pointed at with another 14 % of the text.
- **Its menu is open:** the row, tile or file stays as it is when pointed at, with a line of 1.5 in `accent_ink` at its edge, until the menu is gone. In a list that
  can be chosen from it is chosen instead. A button whose own list hangs below it only stays lit, and so does
  everything on the taskbar.
- **Chosen or on:** the ground with 18 to 20 % of the accent, icon and text in `accent_ink`. A tile that is on has its icon on a filled dot.
- **Has the keys:** a ring of 2 in `accent_ink`, 3 away from the thing. Only once the keyboard is used.
- **Cannot be used now:** half way to the ground, the main button as well: its ground and its words. Not shown at all if it can never be used on this computer.
- **Needs heed:** a strip of the ground with 13 % of `warning`, its text in `warning`, and the button that settles it at the end.
- **Dangerous:** `danger` on the text or icon of the last action, away from the others. The main button is never the one that destroys: the answer that deletes has the ground with 15 % of `danger`, 26 % when pointed at.

Colour never says something alone. An icon, a word or a place says it as well.

**Glass.** The panel, what opens from it, menus, notifications and the searches are see-through, and what lies behind is blurred with a little grain. This is
done for every surface at once, so nothing is drawn see-through by hand: draw solid, with the colours above. Windows and questions about rights or passwords stay solid. Everything must
be legible over white and over black, and look finished with glass turned off (Settings → Appearance → Blur).

### Satin

Settings → Appearance has "Satin look", off by default. It changes light and nothing else: the same colors, lengths, words and movements. What one types in, and every groove, is pressed
into the surface. What one presses stands on it, and goes in while it is held.

- It is never drawn by hand. `Sketch::finished` gives every ground the finish of its color (`Wear::finish_of` in `vde-theme/src/satin.rs`). Where the color does not tell what a thing is,
  the shared part says it: `Sketch::sunk` for a field, `Sketch::rail` for the groove of a slider or progress, `Sketch::piece` with a `Piece` for a knob, a track or a tile.
- All of it is one box in one pass of the shader: a fill from `top` to `low`, a rim of one pixel all the way around that goes evenly from its upper to its lower strength, a shadow within or
  below. The numbers of every piece stand in `satin.rs` in full strength; `STRENGTH` takes 60 % of them.
- Windows, sidebars, the taskbar and panels are nearly even: a trace lighter at the top, gone after 130 px. Pages are even. A button taller than 64 is a card. Large grounds never show a
  gradient one notices.
- A row that is only pointed at stays flat. A list must not become a wall of buttons.
- Knobs are light in both themes. An empty check box keeps a thin outline, as it would be lost in the dark.
- Outlines of windows and pages are 11 % text instead of 16. No glow, no shadow around words or icons, no gloss with an edge across the middle.
- In high contrast nothing has depth. In the flat look nothing of it is computed.

## Letters

The font is the person's (`[text] font`, usually Inter), and every length goes through `Measure::of`, so that a surface grows with the text.

| Size | For |
| --- | --- |
| `Plain` (1.0) | nearly everything: rows, buttons, names, titles of a card in bold |
| `Small` (0.9) | second lines, headings of groups, times, hints |
| `Heading` (1.1) | the name of a page within a panel that opens from the taskbar |
| `Title` (1.2) | the name of a person and the day, on the lock and login screens |
| `Large` (1.6) | the title of a page, a number to compare |
| `Welcome` (1.85) | the greeting of the first start |
| `Huge` | one thing on a whole screen, such as the time on the lock screen, in medium weight |
| `Fixed`, `Code` | what a program reads: paths, commands, text files |

- Weight and tone make order, not size. A row is a plain or bold name with a small faint line below it.
- A heading over a group is small, bold and faint, with only its first letter large.
- Numbers that change stand at a fixed width, so that nothing beside them jumps.
- A number and its unit have a space between them, percent too: "92 %", "31 °C", "2.1 GB".
- What is only known later has its room from the start, so that nothing beside it moves when it comes.
- Text begins on the same line down a card. Icons have a column of their own in front. In a leaf of the panel that holds for its title, its
  rows and its foot: signs of 18 from 20, text from 50, and what stands at the end 20 before the edge. Only a tile and the grounds of rows begin at 10.

## Space and shape

Lengths are in logical pixels at a scale of 1.

| Thing | Length |
| --- | --- |
| Between parts of a page | 10, between cards 8 |
| Around a page | 16 |
| A row in a leaf, with a second line, a slider in it | 38, 50, 36 to 40 |
| The name of a page in a leaf, its foot, a heading between its rows | 44, 44, 32 |
| A tile of quick settings, between tiles | 50, 8 |
| A notification: wide, its icon, from its edge to its text | 344, 32, 56 |
| Around the inside of a leaf | 14, with cards in it 10, of a list or menu 5 |
| Between a leaf and the panel, and the edge of the screen | 6 |
| Around the tiles of the panel, on every side | 4 |
| A floating panel or a notification and the edge of the screen, between notifications | 8 |
| Corner of the panel at 36, 48 and 60; its tiles have 4 less | 10, 12, 14 |
| A row with one line, with two | 34, 46 to 50 |
| A row that folds open, a part below it | 52, 42 |
| A toolbar under the title bar | 40 |
| The heading of a part of a sidebar: above, its line, below | 12, 16, 5 |
| The heads of a list, with totals below the names (Task Manager) | 28, 46 |
| The name of a page with its commands (`PageHead`) | 54 |
| From the edge of a page to its name, and from the words of the last command or the last number to the other edge | 16, 16 to 20 |
| Around what stands at the top of a sidebar, where it is no heading | 10 |
| A field or drop-down, a field to search in | 30, 34 |
| The middle of a search field at the top of a sidebar: on the line of the name of the page beside it, from the title bar | 27 |
| A button | 28 |
| A title bar: slim, normal, large | 32, 36, 44 |
| The icon in it, which lies 10 from the side, the top and the page | 16, 18, 24 |
| The name on an arranged window, its icon | 24, 14 |
| Between arranged windows and around them: cards, with names, no gaps | 8, 6, 0 |
| Icon in a row, of a program in a row | 14, 20 |
| Width of a leaf of the panel | 360 to 390 |
| Widest a page is drawn: rows and settings, columns beside each other | 840, 1000 |
| The magnifier's lens at most, and never more than half the screen each way; its part of the screen | 480 × 320, a third |

| Corner | For |
| --- | --- |
| 12 | what floats: a leaf, a dialog, a notification |
| 9 to 10 | a menu, a card or a tile, an arranged window |
| 7 to 8 | a row, a button, a field |
| 5 to 6 | the smallest things: a chip, a key, a button inside a field |

A corner within a corner is smaller by about the space between them. The line along the taskbar is half as strong as `line`. What floats has an outline of 1 in `line` and one soft shadow of 26 %, both from
`Sketch::card`; a window casts the same. What does not float has neither.

Arranged windows cast no shadow, as none lies over another. The one that is typed into is marked in `accent`: by a line of 2 around it, by a bar of
3 along its top where there are no gaps, or by its name on 19 % of `accent`. The others are seen by 86 %, or 80 % without gaps. One alone has
no gap, corner, line or mark. The line between two that is pointed at or held is 4 wide, in `accent`.

A line is as high as its letters need, never less than the number given for it: `Measure::of` follows the scale of the window, not the size of the text, so what
holds words takes its height from `Measure::letters` or is a least height (`Area::least`). The clipboard history and the emoji grow with the text
up to 1.5, quick settings and a sidebar nobody resized up to 1.3. What scrolls is cut off inside the round corners of its card, never over them.

**The taskbar** is 44 thick, 36 when slim and 60 when large. An app is its icon alone, in the middle of a tile as wide as it is high less 4; the one that is used is a ground of its own with the title of
its window (216 wide), which unfolds where it is. Nothing glides from one app to another. A dot says that an app is open, a line of 14 in `accent` in its place which one is used, a number how many windows it has, a badge in `accent` how
much is new. What is told in words, signs and figures stands to the right, in this order: what takes long as a curve of how fast it goes, what plays, the arrow with what runs in the
background, the keyboard, the clipboard, the signs that open quick settings, the desktops as small maps of their windows, and the clock with the number of what was missed. Whatever has nothing to say is not there.

Every item of it can be moved, removed and set up by itself, in one place: the page Taskbar in Settings, on a small picture of the bar that is always up to date. A right click on an item leads there ("Clock settings"); on the icon of an app in the tray it opens the menu of that app alone.
An item that was not removed is always there, also one that a later version brings.

Nothing is pushed off the taskbar. Titles make room first, then the tiles, then their icons go from 40 down to 16. On an upright one a clock that is too wide
goes on in the next line.

**The start menu** grows out of the taskbar: with a taskbar at the edge both are one surface, without a gap or a line between, and only the free corners are round (12). Above a floating one it is a
card of its own, 6 away from it. It is 660 × 412: a sidebar (196) with the search, the pages, the folders and the buttons, and beside it the page, which has a round corner (10) where the sidebar and the
taskbar meet. Pinned apps are tiles with icons of 32, all apps lie by letter, recent files by day. While something is typed the sidebar tells how many of each kind were found, the best result
stands first as a card with what it can do, and the letters that were typed are bold in what was found. Without the sidebar it is 464 wide and as high as what it holds. It is always at the top and never
outlined when it opens.

Everything of it is set up in one place: the page Start menu in Settings, on a small picture of it that is always up to date. In the menu itself apps are pinned, unpinned and sorted, its edges are dragged,
and a right click hides what it is made on or leads to its settings.

Scrollbars are thin (4, and 7 when pointed at), keep clear of what they scroll and are gone once left alone. Sliders and progress are
thin rails, and lie flat.

## Icons

- Signs are [Phosphor](https://phosphoricons.com): `regular`, and `bold` where they are small. `Icon` in `vde-widgets` names them. Look there for
  one that fits before adding one, and use one sign for one meaning. A filled sign is only for play, pause and skipping.
- A sign that is off is the crossed out one of the same family, not the same one paler.
- Folders, kinds of files and devices have our icons (`crates/vde-programs/assets/theme`), other programs those of the person's theme (Papirus first). Wherever a program is named, its icon stands in front.
- Our own programs (`crates/vde-programs/assets/own`) and devices are Graphite: a dark tile (from `#403e49` down to `#191821`) with a fine light edge, one thin, round sign that goes from near white
  (`#f9f7ff`) to the accent, and one part of it filled with the accent at 42 %. `#c4a7e7` is what is replaced. Calm, never playful: nothing bright, no thick lines, no second color.
- A folder is two shades of the accent with a light edge on its front and a white sign. A kind of file is a dark paper, or a white one on a light desktop, tinted by its color, with its corner folded and one sign.
- All of them are drawn again for 16, 20, 24 and 32 on whole pixels, not made smaller, and with simpler signs where a full one would run together.
- The pointers (`crates/vde-pointers`) are a dark violet with a near white edge and one soft shadow, fitted to each size as well.
- An icon that stands alone has a hint (`told`) that says what it does.

## Parts and when to use them

- **A row** is the usual part: an icon, a name, a quiet second line, and one thing at its end (a tick, a number, a switch, a chevron). The whole of it is pressed. A button at its end lies as far
  from the side as from the top, up to 16, also in a row that fills its card. What lies beside words is in the middle of the row, whatever the height of the words.
- **What is chosen in a list is told beside it** (Keyring): a pane of `bar` at the right, as wide as 296, with the thing's picture at 32, its name in bold over as many lines as it needs,
  what is done with it as quiet buttons of 28, then facts in rows of 26, then groups under small headings. The list never leaves, and the arrows walk from one to the next. Where there is no room for both,
  a press opens the same as a page with an arrow back.
- **Two lines that belong together lie close**: 18 and 16 in a row of a list, and a name over several lines is `Element::CloseProse`. What is read as sentences is `Element::prose`, with more air.
- **The bar of what scrolls in a sidebar lies in its edge**, so that its rows are as far from the left as from the right, whether they scroll or not.
- **A list across apps is grouped** under the name of each, small, bold and faint, in a row of 32 with a caret that folds it. Rows of two lines are 48, their picture 24.
- **A table** has its headings over the edges of their columns, also where a scrollbar takes room beside the rows. Tiles and choices end where the page does.
- **A total** (`Head::total`) stands bold below the name of its column, in one line with the names that have none, and the head a list is sorted by is in `accent_ink` with its arrow. A list of files
  tells its size beside the number of its items instead, so that its heads are low and stand still from folder to folder.
- **How heavy something is** is said by the colour of its number alone (`heat.rs` of `vde-tasks`): `faint` at rest, `text`, `warning`, and bold in `danger` for what slows the computer down. A row has no ground
  but that of being chosen or pointed at.
- **The name of a page** (`PageHead`) is `Large` and bold at the left, with what it is about small and faint after it. Its commands (`Quiet`) stand at the right as a sign and a word without a ground,
  lit only as they are pointed at, what ends or deletes in `danger`. What cannot be done now is faint (`means: None`), and in a narrow window the words go and the signs stay, each with its hint.
- **Search stands at the right end of the head of the page** (`PageHead::searched`) when it searches what the page shows: 206 by 34, 16 from the edge, with a cross while there are words in it. Where the
  page has no room for it, a sign stands there, and the field takes the place of the name once it is pressed. A search that finds what the sidebar itself lists (Settings, Disks, Disk Usage) stays at the
  top of the sidebar (`side_search`).
- **A panel slides out of the taskbar and back into it, and is never scaled**: 24 and 120 ms back. A notification slides to the edge it came from for 260 ms. What changes its size while it comes is never stretched.
- **The icon and the name in the title bar stand over those of the sidebar** (`Chrome::over_a_side`): the middle of the icon 30 from the edge, the name from 49, as every row below,
  and as far from the top of the window as from the first row. Over a folded sidebar
  the icon stands in its middle and the name begins with the name of the page.
- **What is shown and what is chosen in a folder is told at the foot of the page**, 30 high with small words: how many items and their size, in the accent "12 of 18 selected" with the size once some are
  chosen, folders included, and the free space at the right.
- **A graph is soft** (`soft_graph`): a curve of 1.25 through averages, round at its bends and ends, which never goes beyond what was measured and ends 3 before the edge of its frame. Below it lies 22 % of the
  accent that fades to nothing at the foot and at both ends. A small one is 46 by 26 with corners of 6, and slides without changing its shape. A large one has a thin grid and frame.
- **A row that asks something** (a password, a code) opens where it lies (`Quick::Opened`): the row stays as it was among the others, and what went wrong, the field, its
  hint and the answers hang below its name, 10 apart. A card with room of its own around a row would push it out of line.
- **Rows in a card** (`in_a_card`, `Sheet::card`, `Sheet::group`, `Element::Rows`) belong together without lines between them: one `raised` card with a room of 4, rows of 38, or 48 with a second line, signs of 18
  from 12 and names 12 after them. What is opened, or is the one in use, lies in the same card on `raised` with 6 % of the text, with its parts below its name. Fields and drop-downs in
  such a card are wells: `ground` with a thin `line`. A heading stands 18 below the last card and 6 above its own, with the switch of the whole group at its end.
  Every page of settings is made of this one kind of card, also where an app shows its own settings.
  A slider takes half of its row, 150 to 230 wide, so the name beside it stays whole in a narrow window. Where the words still do not fit beside a control, it stands below them: a slider or a field as wide as the row, a value as a word under the name. An undo arrow takes room only while it is there. With large letters a row of two lines
  grows until 6 are free above and below them. Tabs that do not fit give up room from the longest name first.
- **A page of the settings** begins with its name in a line of 28, 19 below the window's edge, with the one command for the whole page at its end. 24 are free on both sides and below, 14 lie
  between the name and the first card, 16 between the name and a heading. What a page is about is told where it is searched for, not again below its name.
- **A search of settings answers with the settings** (`finding.rs`): the rows themselves, ready to be used, in cards under "Page · Group", with "Show on page" at the end of the heading, and the
  letters that were sought in bold `accent_ink` (`Element::sought`). Pages called so stand first, pages that are only about it last. The sidebar stays whole with nothing chosen in it, the field
  keeps the keys, and Escape, Back or an empty field bring back the page that was open.
- **What is in use stands first** on a page about connections or devices, with what people ask about (speed, signal, address, volume). What is set seldom is one step deeper, on a page with an
  arrow back, which Escape takes as well.
- **What a key turns up or down**, the volume, the brightness or the microphone, is shown in a card of 248 in the middle of the screen, two thirds of the way down: sign, name and
  number in one row, and a plain bar of 4 below, without a knob, as it is only shown and not moved by the pointer. It grows in where it stands and fades away there evenly in 280 ms.
  What is muted keeps its bar, in `faint`, and says "Muted" in place of the number. A muted microphone is its sign and "Microphone muted" alone.
- **What records the screen has a control** right at what is recorded: 14 below its lower right corner, inside that edge where there is no room, and at the top in the middle for a whole screen. It is a
  card of 40 on `bar` with a red dot, the time in bold, Pause and "Stop" on 18 % of `danger`, never in the recording. What is recorded is marked by four red corners of 22 by 3 that stand 6 outside of it, without a line between them. After 3 s it folds to the dot and the time at 80 %, and unfolds as it is pointed at. It can be dragged
  away and then keeps its distance to what is recorded. Paused, its dot is hollow and its time faint.
- **A screenshot is made at its area.** The size stands 10 above the upper left corner, the tools stand in a column beside the right edge, what can be changed of the tool in the hand hangs beside that column, and what
  can be done with the area lies below its lower right corner, with what Enter does last and in the accent. Each moves inside the area where the screen has no room for it. They are cards on `bar` (`Element::Slab`) with corners
  of 11 and 5 around buttons of 28 to 32, and nothing of them moves in like a window. What is left out is 50 % darker, 38 % while a window is pointed at.
- **A screenshot that waits is counted down at the top** in the middle of the screen: the seconds, a line that empties, "Capture now" and a cross. Escape is left to the apps and does not end it. It is gone 600 ms before the picture.
- **Each thing that sees the screen has a sign of its own on the taskbar**: the recording with its time, and one for each app the screen is shared with, which its hint names. A click ends that one alone.
- **A level** is a line of 3 in `success` below its slider, with a mark of 2 at the loudest moment of the last second. It is measured only while it is seen.
- **A tree** (`Element::branch`) is a list of rows of 32 to 34, lit as they are pointed at and when they are chosen, in which what is inside something is 22 further in, so that its picture lies below the name of what holds it. A sign before a row unfolds it, a box
  before that ticks it, and the row itself is chosen like any other. Right unfolds a row and then goes into it, Left folds it and then goes out
  to what holds it, and Space ticks it. Where a row is too long only its words give way, each with "…".
- **A table whose rows unfold** (`Element::branching` around a `Line`) keeps its columns where they are: only the picture and the name go 22 further in for each step, the sign that unfolds stands before the
  picture, and the head of the names is `inset` by 19 so that it stands over them. A press on the sign unfolds and chooses nothing.
- **Photos lie by day** (`Element::Album`): under the name of each day, small and bold with a faint count, the photos fill rows of one height from edge to edge, 6 apart, each in its own shape with corners of 6.
  A row that cannot be filled is not stretched beyond 1.3 of its height. Where photos are only looked at (`Album::keeping_its_height`), the last row of a day keeps the height of a row instead of sharing out what is left. A chosen photo has a ring of 2 in the accent, 2 away from it, and the name and time of the one under the pointer stand on it over a dark
  fading. What has no picture shows its sign and name. The place of every row is known before any picture is, so nothing moves while pictures come.
- **A photo grows out of its folder** (`Canvas::lies_in`, `Photo::flies`): opened, it goes from its tile to its place in the window while the folder fades behind it, and left it goes back into its tile, in a quarter of a second. Turned back
  on its way it goes on from where it is. Where nothing is to move it is there at once. What flies is never cut off or squeezed: it keeps its shape and covers the place it has just then.
- **One line zooms from the folder to the pixels** (`Element::Closeness`): the sign of the folder, a track of 112 with marks at 30 % for the whole picture and at 64 % for its pixels, the sign of an image, and how close it is as a word
  that opens a menu. A drag to a mark holds there. In a narrow window only the sign of the folder and the word are left. Turning the wheel on beyond the whole picture leaves it for its folder, but only once the wheel has
  rested, so nobody falls out of a picture by turning too far.
- **The title says where a picture lies** (`App::title_before`): the folder stands faint before the bold name and goes back to it when pressed. Where there is no room the folder gives way down to 90, then the name, and the
  place among the others always stays. A narrow window shows the name alone.
- **The path of a folder is its name** (`Element::Trail`): the name of the folder is `Large`, the folders above it stand small and faint before it and go to them when pressed, and what it holds or what is
  chosen of it stands small after it, in `accent_ink` once something is chosen. Where there is no room the folders above give way first, as "…", then the name.
- **A drive in a sidebar** says how much is free at the end of its row in small, and how full it is as a bar of 3 below its name in the ink of text, in `warning` from nine tenths on. What a running copy will still
  bring is in the accent after it. What is going on stands at the foot of the sidebar (`Aside::foot`), which does not scroll.
- **A narrow window keeps its sidebar as signs** (`Aside::is_a_rail`, 52 wide): each `Spot` is its sign alone with its name as a hint, and a bar stays below the sign of a drive.
- **Files are dragged from where one grabs them.** In a list the whole column of the name drags, with the empty room after the name, and so does all of a row that is chosen already. In a view
  of tiles the whole tile does. A frame to choose by begins in free room: below the rows, at the edges, between tiles, and in the columns beside the name of a row that is not chosen. With
  Ctrl or Shift it begins anywhere and adds to what is chosen. One that is not chosen is chosen and dragged alone, one of several takes the others with it, and a click on one of several
  chooses it alone only once it is let go. Either begins after 4 units.
- **Things that are changed where they lie** (`Element::Folding`) are rows of one card. The one that is opened parts from the others into a card of its
  own, outlined towards the accent, and what it holds lies in named rows below it.
- **Entries that open where they lie** (`Element::Gathering`) do the same with rows and parts of any kind, such as the passwords of an app: what is removed or found
  glides, and those below an entry that opens make room.
- **A press is seen.** What is held down is lighter than what is pointed at, its sign dips by 2, and it fades back when it is let go. What was copied is answered on the button itself: its sign
  turns into a tick for 1.4 s.
- **What lies beside a row goes with it.** One card for all of them: it glides to the next row, and grows into a larger one instead of being put in its place. What turns to the other side at
  the edge of the screen glides there as well.
- **A tile** turns one thing on and off. It is small (its sign alone), medium (two beside one another) or large (the whole width). Its chevron leads deeper, to a page that slides in at the same place. Under its
  name stands only what is worth knowing, such as the network or the time it ends, and never "Off". On, it is the ground with a fifth of the accent and its sign and words are in `accent_ink`.
- **Quick settings are set up in one place**, the page Quick settings in Settings: which tiles and parts are shown, their order and their size, below a picture of them. The panel itself has no edit mode. Its pencil and a right
  click ("Customize in Settings") lead there, and from a tile to that tile.
- **A list that is open keeps its order.** What is turned on, connected or played stays where it is under the pointer, and what is new comes last. It is put in order the next time it is opened (`stays_in_order`).
- **A slider shows its number only while it is moved**, on a small card above its knob. Only what can be dragged has a knob, 14 wide and 3 away from its rail of 4.
- **A notification** is its icon at 32, its title in bold with its age at the end, and below it what it says, its progress, its picture, its buttons and its field, all from one line on. Its name is not written, as
  its icon says it. What is urgent has a red sign, never a red frame, and no line runs down while it waits.
- **What was missed** lies under the small faint name of its app, without boxes. Pointed at, a row has a cross, and a chevron where it holds more: its whole text, its buttons and the field for an answer. An app shows its
  last three.
- **Everything that can be worked is lit** as it is pointed at, and once more as it is held: rows, buttons and signs in rows, chips, tiles, the parts of a choice, steppers,
  drop-downs, boxes, colours and pictures to choose from, chosen or not. What is chosen and would do nothing when pressed again stays as it is. An element gets this from `Pen::light`
  (or `light_a_part`, where several parts are one target) and never mixes a tone of its own. The light comes and goes as a `Glow` does, and the pointer stays an arrow.
- **A switch and a slider** have a ring of their own colour around what is moved (3 around a switch, 5 around a knob, at 24 %, and 20 % more when held), as they are
  too small for a tone alone. The track of a switch turns 14 % towards its ink (6 % where the ink is the lighter one, as light is seen sooner), and its knob is 3 longer while it is held. Where the whole row turns a
  switch, the switch is lit from anywhere in the row.
- **A switch** acts at once. There is no "Apply" where a change can simply be taken back.
- **The picture of the displays** is changed as a draft: Reset and Apply stand at the end of the line below it only while it differs from what is set. What is dragged is drawn to
  what is within 9 of it, casts a shadow and shows its landing place as an outline in the accent, with a line of 2 along the edge it shares with another. Let go, it glides there.
- **A switch that asks a service first** (`Awaited`) stands where it is wished at once, with a busy sign before it (in the dot of a tile) and a word: "Turning on…". Then
  the truth takes its place. Where it fails, or nothing comes for 10 seconds (60 for a VPN), it goes back and the reason is said on its page or in its row. A tile says "Not turned on", with
  the reason in its hint. No page keeps such a state by hand.
- **What fills up** (`view/blocks.rs` of `vde-fetch`) is a map of blocks of 13 with 2 between, in the order of the file: `raised` what is missing, 78 % of the accent what is there, `text` where it is
  being filled just now. It is grey while it is paused. The server that is pointed at below it lights the blocks it will fill.
- **A list that is an order**, such as what waits to be downloaded, is put in another by dragging a row (`shuffled` around an `Element::Area` in an `Element::Many`). The row moves up and down only, the others make
  room, and its menu and Alt with the arrows do the same.
- **A box to tick** (`Element::Tick`) is for what is chosen now and done later, such as the files to unpack. It is ticked, not, or partly where only
  some of what it stands for is. In a row of a list it is pressed on its own and the row stays unchosen.
- **What can be pressed or typed into is seen without looking for it.** On a card a button is `lifted`, and a field is `raised` with a thin `line` round it.
- **The size of a window is told to its app in the lengths of this page**, the same at every scale of the screen, so that its layout does not hang on it.
- **Alt+Tab** shows each window in its own shape: pictures of 150 (15 % of a tall screen, 220 at most) with a head of 32 above them, in rows in the middle of a card with 10 around. As windows get more, the
  pictures get smaller (128, 108, 86 and so on), until the card takes no more than 60 % of the height. A very narrow or wide window is cut and shows its top. One that is minimized has its icon of 32 on `raised`.
  The chosen one has 19 % of the accent and nothing else; the one pointed at has a cross at the end of its head. As icons they are 48 in cells of 76, eleven in a row, with the title of the chosen one below.
  The card hides twice as much of what lies behind it as a search does.
- **Pointing at an app in the taskbar** shows a card for each of its windows, side by side, so that all are seen at once: a head of 16 with the icon, the title and a cross, and below it the live picture, 128 high. 6 lie
  between the cards and around them, and "New window" is a slim row below. What does not fit gets smaller together, down to 60 %, then lies in two rows and in three at most. A row that is up to a quarter shorter than
  the longest grows to both edges, a shorter one stands in the middle. Beside an upright taskbar the cards are 204 wide and lie below one another, then in two or three columns. Only what fits in none of these is a list of 236
  beside one large picture. Where a window closes or opens, the cards and the leaf glide to their new places in 220 ms, and the pictures go with them. Going over to another app is at once.
- **All windows** lie over the wallpaper, which is darkened by 42 %. The desktops stand at the top, 11 % of the width of the screen, with their names and "New desktop" at the end of the row. The windows lie below them
  in rows that stand on one line, each nearly as tall as the others. What lies on the wallpaper itself is white with a soft shadow, in light as well. The one pointed at has a line of 2 in the accent round it
  and a cross of 26 inside its corner, 8 from both edges. A right click opens the same menu as on its title bar.
- **A page stays as wide as it is read with ease**, in the middle of a larger window (`Element::page`), so that a name and its switch stand together. Lists
  and tables of many columns take the whole width.
- **A row says its whole sentence.** A choice between a few values (`Setting::Choice`) is one word with a small arrow, without a ground at rest, whose arrow ends with the
  row, and it opens a menu with a tick at the chosen one. Pages and views of one thing (`Element::Segmented`, `Element::Switcher`) are words from the left, 20 apart, the chosen one in `text` with a line of 2 in
  the accent under it that glides along, the others `faint`; a strip over a whole page lies on a hairline. Nothing of this lies on a bar or in a box.
- **Title bar and sidebar are one surface, and the page lies in it.** Both have the ground `bar`. The page is `ground` with a corner of 10 where the two meet, and its `line` runs along the top, round that
  corner and down, never broken off. `Element::framed` draws it, and so does an `Area` of `Ground::Bar` that stands at
  the left from the title bar to the foot, or at the right from a toolbar to the foot: then the corner is at the right. Between two of them the page is round at both. An app draws no line of its own there.
- **A word in the title bar** (`App::title_word`) stands after the name of the app and says what the whole window shows, such as the camera in use. The name is then `faint`, the word `text`, and its caret opens the
  others. It has no caret while there is nothing to choose or it cannot be changed.
- **Values under a picture** stand in one line of 54 at the lower edge: each is its name in `faint` above and what it is set to with a caret below. One of a few things opens a menu. A number opens a card of 250 to 270
  with a slider, its name and, where the device can set it by itself, "Auto". Both open upwards over the picture (`App::opens_above`), so that what is slid is seen in it at once. What does not fit lies behind "…" at the end. A value keeps the
  width of its widest text, so nothing beside it moves while it is slid.
- **Pages in a column too narrow for their words side by side** stand below each other (`Element::Segmented` does so by itself), and Up and Down go through them.
- **A sidebar begins right below the title bar.** The name of each part of it (`Element::heading_of_a_side`) stands 12 below what is above it and 5 above its rows, the first as well as
  those further down. With larger text its middle stays 20 below. So the first name is in line with the toolbar beside it, and nothing is empty above it. Where a field or a row is the first thing, it stands as far from the top as from the side.
- **Entries of a sidebar lie close**, 34 each and 46 with a bar below the name. The chosen one is written in the accent on the accent at a fifth, no bolder than the others.
- **The heads of a table show no lines between the columns** until the pointer is over them. A column is still widened at its edge.
- **What is chosen in a sidebar is in sight**, however the page was reached. The toolkit scrolls to it as it changes.
- **Buttons**: one main button at most, last in the row, named after what it does ("Connect"). The way out stands before it and is quiet ("Not now").
  The answers to a question stand together at the end of their row, on the right (`Element::answers`), in every dialog, popup and question.
- **A foot that ends with a button** and begins with a field or a button is as far from the edge at both ends.
- **Everything that asks looks the same** (`Prompt`, `Answered`, `Plea` of `vde-toolkit`): an administrator password, a permission, sharing the screen, the keyring, SSH and git, a file that
  exists, saving changes. It has no bar and no cross: the quiet answer and Escape say no, and it is carried by any empty place in it. At the top is a page of `ground` with corners of 10 below and its `line`
  along its lower edge, 18 around what it holds: who asks, its icon at 32 (or a sign at 19 on a square of 34, in the accent or `danger` at 15 %), and 14 beside it the question in bold with a faint line below;
  then, 16 below, what belongs to it, 12 apart. A list of names (`Element::named_in_the_question`) begins on the line of the question, not below its sign. The page lies on a foot of `bar`, 50 high. There the answers lie at the right, 30 high, 8 apart and 10 from the edge, and at the left, in line with the page, at most
  one more thing (`OnTheFoot`): a box to tick, a name, a word with a small arrow where there are a few values ("While the app is open", the administrator), or an answer without a ground that goes another
  way ("Don't save", "Skip"). It is 440 wide, 760 where pictures are chosen from. A dialog that is filled in and is no question keeps its bar and cross, and its last row of `Element::answers` comes to lie on
  the same foot by itself.
  - Nothing behind it is dimmed or moved. What is asked stays where it is while a line comes or goes, the buttons go with the lower edge, and nothing stretches.
  - While an answer is looked at, the main button shows that it works and the field keeps its dots. What went wrong is one line with a sign below the field, which has an edge of 2 in `danger`.
  - A password has an eye that shows it. "Caps Lock is on" is said before anything is wrong.
  - Enter gives the main answer and Escape the quiet one. Where an answer deletes, or cannot be taken back, the keys rest on Cancel from the start, with the ring seen.
    The sign of what is destroyed stands beside the question (`Question::deletes`, and `Question::destroys` with a sign of its own), and its way out is always "Cancel".
  - Who asks is what the system knows of it, never what the app says of itself. Where nothing is known it is "An app".
- **A window whose app is not responding** keeps its last picture below a veil: `raised` a fifth lighter, at 72 % where it is dark and 55 % where it is light, which comes and goes in 200 ms. Its title ends with "(Not responding)", which is never cut
  off, and the pointer over it is the busy one. It is moved, sized and put away as ever, its picture stays where it is, and what is new beside it is `ground`. The taskbar marks its icon with an
  hourglass. The question "… is not responding" hangs in the middle of that window alone, with "Wait" and "Close app", and goes by itself. An app that was paused has the same question, says "(Paused)" and keeps its colours.
- **A menu** is for actions on the one thing it was opened on. Groups lie apart, keys stand at the end, dangerous ones come last. What ends something,
  deletes it or moves it to the trash is in `danger`, what halts it in `warning`. Closing a window is neither. Where no entry has an icon there is no room for one.
  A row is 30 high with corners of 6 and 10 aside, its sign 16 and `faint` in a place of 18, its name 10 after it, and its key small and `faint` at least 24 after that, in line with the keys of the other rows.
  Groups are 9 apart, without a line. A tick is in the accent and takes the place of the sign. A menu that is longer than its room ends with an arrow of 22 above and below, which scrolls it while the pointer rests there.
- **A submenu** never takes the place of its menu. It opens beside its row, with its first row level with it and 4 over the edge of the menu, which stays open
  with the row marked. It goes to the other side where there is no room, and up where the bottom has none, and it may leave its window.
  It opens 150 ms after the pointer came to rest on the row, and at once on a click, Right or Enter. Left and Esc close it alone. On the way to it the pointer
  may cross other rows, as long as it heads for the near edge and rests on none for 300 ms. Resting on another row closes it after 150 ms. A row that leads to one has `›` at its end (`Entry::LEADS_ON`), and
  its message only offers the menu (`Desk::offer`, or `Desk::offer_as_a_submenu` where it is known only later), as it is sent when the row is pointed at: it may change nothing.
- **A row of tools** (`Element::Tools`) lies under the bar of a window whose things can be changed: the main button first, the others bare on the bar in groups
  parted by a line of 18, 44 high with 8 around. What the main button can do in other ways is in a menu behind its chevron. What cannot be done just now is
  at 45 % and says why while it is pointed at. Where the row is too narrow the words go and the signs stay.
- **How something looks is not in its menu.** It is in a leaf or a page with one switch or choice in a row, and the menu leads there.
- **What a field offers while it is typed in** is one box with it (`Element::drops`): one outline around both, a thin line between them, over what lies there, so that nothing moves. What was typed is
  bold in each row, the arrows walk through them, Tab takes one over and Enter goes to the marked one.
- **A drop-down** is for one choice among a few names. Fonts are shown in themselves, colours as dots, places as small pictures. Its list ends where the word ends, or begins where it begins where there is no room, and is at least 128 wide. With more than 12 names
  it has a field for searching at its top, which has the keys from the start, and it keeps its size while it is searched.
- **A hint** is one line: what it is, and its key small and `faint` 12 after it, with 9 aside and 5 above. A name that is too long for 300 wraps. It says only what is not read beside it already.
- **A row of names to choose several from** (`Setting::Several`) goes below its name where there is no room beside it, and breaks into even lines where one is
  too short, so no name is cut.
- **A dialog** asks one question. What can be undone is done without asking, with a way to undo it. It is a window of its own, as About, a
  question and a leaf that hangs at nothing are: it opens over the middle of the window it belongs to and is carried anywhere, by its bar or the empty places of a question, to another screen too.
  It is as high as what it holds and scrolls only where the screen ends. Its window hears nothing until it is answered, Escape and the cross close it,
  and Enter does what the filled button does. A leaf beside what was pressed stays one.
- **A dialog that makes something** looks like a question: the picture of what is made, 32, its title and a quiet second line, then its parts as words on a line, then a field and cards with a value at
  the end of each row, as in Settings. At the left of its foot one line sums up what is chosen on the parts that are not in sight (`OnTheFoot::Said`). What is wrong stands there as well.
- **A few names of one or two syllables to choose one from** are tiles of 32 that share the width, 6 apart (`Element::Tiles`). One line below them says what the chosen one is good for.
- **What cannot be had with what else is chosen** stays where it is, drawn half way to the ground, and its second line says why (`Element::off`). It is no stop for
  the keys. Where a whole part cannot be had it says so in its middle, and offers what can.
- **The end of a field** (`Element::ended`) is for what belongs to its text and is not typed: an ending, an eye that shows a password, a tick once it is repeated.
- **Words that are collected** are keywords of 24, 6 apart (`Element::Keyword`), each pressed to be taken away. The hollow one at their end adds another.
- **Facts** (`Element::Facts`) are names and what they are, on a raised ground without lines: the names faint, 16 beside them what they are.
- **The line below the name of a setting** is told in full, on as many lines as it needs, and its row grows with it. It is never cut. Where a row's words and what is set do not both fit — as soon as the name would be cut or the line below it would need more than two lines — what is set goes below the words over the whole width, while a switch stays beside the words.
- **Settings** of a program are a page of its own (`OwnSettings`), which follows the system until something in it is changed. A changed row has an arrow back.
- **Panes** (`Element::halves`) part what is left by a thin line that is dragged, side by side or one above the other. With the keys the line shows a
  grip: the arrows move it, Home and End take it as far as it goes, and Enter gives it back its usual place, as a double click does.
- **A page with parts** names them side by side at its head, where it has too much for one view. Ctrl with Page Up and Page Down goes from one to the next,
  and what is searched for opens the part it lies on.
- **A choice that is best seen** is a row of large pictures (`Element::Footed`), one above the other where there is no room. A press on a picture chooses it, and says
  what it will do while it is pointed at. What belongs to one of them stands at its foot. Small pictures go on in a line below (`Element::Wrapped`).
- **A date** is a month (`Element::calendar`): its name, "Today" once another is shown, an arrow back and one on, and six weeks of days. Today is
  filled with the accent and the chosen day tinted. Where days can be chosen, the arrows go by days and weeks, Page Up and Page Down by months and
  with Shift by years, Home and End to the ends of the week.
- **A time** is stepped by a quarter of an hour (`Setting::Stepped`): −, the time and +. The arrows and the wheel step it too, and a press on the time opens
  the finer choice.
- **A number** is a stepper whose middle can be typed in (`Element::spinner`). The arrows and the wheel step it by one, Page Up and Page Down by ten. It
  is taken as it is typed, as soon as it is one that fits, and a sign that can go no further is half gone.
- **A colour** is picked from dots in one row, those made from a picture or by the person parted from the ready ones. One of the person's own is
  mixed (`Mixer`): a field of how strong and how bright, the hues in a line under it, then the colour and how it is written. The arrows move the
  marker by one part in a hundred, with Shift by ten.
- **Rings** (Disk Usage) show what is inside what, five deep: 2 between parts, corners of 3, and the largest first from the top, clockwise. The first ring has the accent and five colours turned away from it, from
  `Wear::in_a_ring`, and each ring outward is quieter. What is chosen has an arc of 3.5 in `accent` at its inner edge. What is too thin to be seen is one part. A name stands in a part only where it fits whole. Details are
  in a card beside the part, never under the pointer, once the pointer has rested. The middle goes up. A folder that is opened turns and widens to the whole circle from where it was.
- **Letters in a grid** (`Element::Grid`) fill what is left of a window on a ground of their own, 8 from its edges. The block of the cursor is an outline where
  the window has not the keys.
- **Pages of a document** (`Element::Plane`) lie on `floor`, 16 from its edges and 12 apart, with a thin `line` and a soft shade. They are paper: white whatever the theme, until
  the person chooses dark pages. A page that is not drawn sharp yet is shown blurred, never empty where a small picture of it is there, and nothing moves as it becomes sharp. What is found has the tint of `warning`,
  the one that is gone to a stronger one with an edge, and what is chosen that of the accent; on white paper both are as bright as the paper, and the letters stay black.
- **A keyboard on the screen** has keys 4 apart with corners of 7: what writes is `lifted`, what does something is `raised`, or `ground` where the card below is `raised` itself. One that is held for the next key has the tint of what is
  chosen, and one that stays until it is pressed again has a line of 2 below its name as well. What Shift gives stands small in the corner. Above the keys are the proposed words, docking or floating, and the cross.
  Docked its keys lie in the middle and its ground reaches both edges, floating it is a card like a menu.
- **What floats over the windows** (the floating keyboard by the free part of its head, the click bar by its grip) is carried from there alone and stays where it was let go of, in the same place of a larger or a smaller screen.
- **A click that is waited for** is a ring around the tip of the pointer, 15 from it and 3.5 thick, dark and half seen at first, that fills with white from the top as a clock goes, so that it is seen on any ground. It comes after
  120 ms, so that a pointer that only slows down has none.
- **Nothing here yet**: an icon, a bold line, and a quiet one that says what will come here or what to do.
- **A message** of a program stands at the foot of its window, in the middle, over nothing that is pressed. A click on it puts it away.
- **Where something goes** lies at the right of what it comes from, in Archives 280 wide on an `Area` of `Ground::Bar`: the folder as a drop-down, what is in it already at half strength, and
  between that, in `accent` and where its name puts it, what will come. Then how much room there is, as a line of 3 with what is needed in `accent`, or in `danger` where it is too much, and the
  main button in the foot. The same place asks for the password, shows how far it is and tells how it ended. In a narrow window it is the foot.
- **Each row tells how far it is** while many things are worked on: a tick in `success`, or a line of 3 with its share, and what still waits is at half strength (`Line::ends_with`).
- **A page of text** (`Element::Editor` with a `Margin`) is the text alone, from edge to edge. A mark of 2 stands 10 after the numbers: `success` for a new line, `accent` for a changed one,
  and a dot of 6 in `danger` between two where one is gone. The same marks, 6 wide and 3 tall, and what is found stand on the scrollbar. A click on a mark hangs a card below its line with what was
  there before. What another app wrote stands below the lines it changed, tinted by 11 percent, each called by its name at the right.
- **Finding in a text** has a row of 44 under the tabs (`Ground::Band`), never a card over the text. What is found has a corner of 3 and the accent at 26 percent, the current one the whole accent.
  While it is replaced, the old word is struck through and the new one stands after it, in bold `success`, before anything is changed.
- **Something about the whole page**, such as a file another app changed, is said in the same row, tinted by `warning` (`Ground::WarningBand`), with what to do at its end.
- **The foot of a text** is 30 tall without a line above it: at the left where the cursor is, at the right the language, which opens everything else about how the file is written. What is usual is
  not said there: an encoding or a line ending only where it is another one.
- **What a window works on** shows in its foot (`Ground::Foot`, a line above it): what is done, how far it is and how long it takes, with Cancel at the end. What is
  above it can be used meanwhile. When it is done the foot says so, with what to do next.
- **What takes long** goes on without its window. Closing it offers "Keep going" first, then "Stop and close", then "Not now". The taskbar shows how far it is and how fast it goes,
  and a notice says when it is done. Leaving says what is not finished by its name.
- **What the files app works on**, such as deleting, moving to the trash, copying or compressing, is told at the foot of its sidebar: a small soft curve with what it is, the
  percent and the time that is left, and a cross that stops it. It comes once the work took half a second and glides away when it is done. Several have an entry each, at most three, and
  then "2 more". In a sidebar of icons the curve stands above its percent. A click opens the page of it in place of the list: what is done, the time left, the speed and where from, the large
  curve of the speed, which grows to the right as the share does, what is at hand, and what else runs or waits. Nothing waits for a count: until it is known only what is done is told, and the
  curve fills without a share. What could not be done stays there until it is closed, each with its reason and its folder. The taskbar shows how far it is as well, and what is gone leaves the
  list as it goes.
- **What went wrong** is said where it happened, in one sentence and with what to do, and leaves what was typed as it was.
- **An app that cannot start** is one notification with its name and icon: "FileZilla could not start", and below it what is missing. Nothing is said where the reason is not known.
- **The clipboard history and the emoji** are cards of 372 on `bar`, 520 and 460 high however much is in them. At the top, 10 from the edges, is the search, which has the keys; the
  broom that clears everything stands at its end, and a cross once something is typed. Rows are 38 with signs of 18 from 20 and words from 50, and a picture is 150 by 64 in a row of 76. Groups are "Pinned",
  "Today", "Yesterday" and "Earlier"; what is found has no groups, and its words are bold where they were searched for. A row has no time, number or button until it is pointed at, and then a pin and a bin. What is edited opens in
  its row. The groups of the emoji are signs with a line under the one in sight, and the name of the chosen one stands at the foot.
- **The lock and the login screen** lie on the person's own picture, dimmed: the time and the day at the top, the person below and a field of 264 by 36 in the middle, and the rest in the two lower corners as
  signs and words without a ground, 16 above the edge and 18 from the sides. What plays stands at the left of the lock, the desktop and the keyboard at the left of the login screen, and the network, the battery and the power button
  at the right. What can be pressed is lit by a little of the text over the picture. "Wrong password" stands in the emptied field itself, whose edge is `danger`; everything else that is said is one line below it. Nothing tells whether
  it was the name or the password.
- **Power is always in the start menu**, at the foot of its sidebar or beside the search. The other buttons are chosen in the settings.

A right click opens a menu wherever something can be done. What a right click offers can be reached in another way as well.

The pointer stays an arrow. It is a hand only over a link, a bar over text and a double arrow over an edge that can be dragged. While something is
dragged it stays an arrow, with a plus where it would be copied, as a hand hides the place it would land.

## Movement

- Inside a window the toolkit moves things by springs (`Mover`): give a thing a lasting name and it glides, comes and goes by itself. There
  are no timers and no curves of one's own.
- **Another folder is there at once.** Another folder, place or view of the same list takes the place of the former one in one picture (`Element::turning`): whole, in full strength and
  where it belongs. It does not slide, rise or fade, and no row moves on its own. This holds for Files, for Archives and for the dialogs that choose a file. The sidebar, the toolbar, the heads
  of the columns and the foot stand still, also while a folder is empty or still being read, and what was shown stays until the next is there. What arrives on its own, such as a picture that
  was just taken, may come from somewhere (`Element::arriving`).
- **The parts of an app lie on a strip** (`Element::tab_of`). Tabs, what lies deeper behind a link and comes back with "Back", the steps of a guide, the settings of an app and the tabs of a
  window lie side by side. The old and the new page move together as one strip, in the direction of what was pressed, for about 180 ms, and end softly. They are cut off at the edge of the page and
  never seen through one another, and nothing is pale. A tab far away is as near as the next one. Meanwhile the mark of the chosen tab glides along (`Element::with_one_mark` where it is not one
  control).
- **Another entry of a sidebar comes a short way** (`Element::entry_of`): the old page is gone in the first picture, and the new one glides the last 24 into place, from below when it is further down
  the list and from above when it is further up, in full strength from the first picture. A whole page height would rush every line past the eye for what is one step in a list. The
  entry in the sidebar is marked at once where it is, and the mark of the former one fades in two or three pictures (`Element::with_one_mark` around what lies on the ground of the
  sidebar). Nothing slides from one row to another, and a row held down is tinted towards the mark, not darkened.
- **What both pages have stands still.** A head that is the same on both lies outside of the strip, and so do the tabs themselves. A page that is opened from another and has a way back, such as
  the health of a drive, brings a head of its own.
- **Pressed in the middle, a strip goes on from where it is**, without a jump and without waiting for the first movement. What is pressed on the new page counts from the first picture. In Calm
  and with less movement the page is simply there.
- **What is behind a question holds still.** When a dialog or a prompt of the system opens, the window behind it does not move, fade, grow, darken or lose its
  colours. Only the question comes forward, in 170 ms, and goes back in 120 ms, in every style.
- **What leaves never stands still.** It shrinks and fades by one curve, from the first refresh after it was closed to the last, and is never shown
  twice in the same place. A step too small to be seen with a fade that comes late looks like a stutter.
- **A dialog grows to what it holds.** Where another part is opened or something arrives, its window goes from the old height to the new one in about 180 ms. Its
  top edge stays where it is and the bottom moves. What it holds is uncovered, never stretched. With less movement it is there at once.
- What the compositor moves goes by one of four styles, which the person chooses in Settings → Animations. Each is one material and one idea:
  - **Depth**, the usual one: slow and even. Things come forward and sink back, and nothing crosses the screen. What lies around an open leaf of the panel
    is neither darker nor blurred, in no style.
  - **Flow**: soft. A thing grows out of what was pressed and goes back into it, and a leaf of the panel is its button opened. Only what
    arrives may go past its goal, by a hair (windows 1 %, menus 3 %). The others are damped just enough to arrive without creeping, and pass it by less than a pixel or two.
  - **Hinge**: quick and exact. Everything is hinged to an edge and unrolls or slides from there, solid all the way. A new size is uncovered, never stretched.
  - **Calm**: for who feels sick from movement. Nothing changes its place: things fade in and out where they are, a new size is there at once, and inside windows
    nothing glides either. Only what the hand moves moves. Programs are told to do the same (`reduced-motion`).
- "Custom" is the fifth choice: windows (200 ms), sizes (220), desktops (260), menus (130) and notifications (220) by timed curves, each to be changed or
  turned off.
- A window that gets another size is seen as it was until that has faded, which takes three pictures: Flow stretches both to where the window is by then, Depth and Hinge
  show each at its own size, so that no letter is ever squeezed. It is not moved before its program drew it anew, for a tenth of a second at most.
- While words are typed to search for, what is found is simply there.
- **The pages of a card push one another** (`Quick::Arriving`), in a leaf of the panel and wherever else it is used: what is deeper or further along comes in from the right and what was
  there leaves to the left, and back the other way, side by side and never over one another. Meanwhile the card glides to its new height from the side that holds it to the panel.
  What is pressed on the new page counts from the first picture. In Calm the one is there in place of the other.
- A card that gets higher or lower glides, and what lies in it hangs from its top. A part that comes or goes in it is a `Element::gliding` of a lasting name.
- Something pointed at is lit in the same picture and dark again after two or three, so that a pointer which goes down a list leaves no trail.
- **What fades crosses over with what lies behind it as one picture**: of glass, the blur gets no stronger than its card. It is solid after a twentieth of a second while it still moves, and
  gone as soon once it leaves.
- **Alt+Tab switches as the keys are let go.** The list is there with the first press and gone as the keys are let go, without any motion, in every style. The window that is switched to is
  simply in front, also one that was minimized. After a quick tap the list stays until it was seen for 150 ms, while the window is in front already.
- A question asked in a list pushes its rows down as one with them and takes them up again. What was cleared fades out as a whole before the words that say so come.
- A leaf that opens again begins at its top, with nothing typed and on its first page, however it was left.
- What is on as it comes into sight is on from the first picture. Only a change that is made is shown as one.
- An icon stays until another is there to take its place, whatever is looked up anew.
- As light becomes dark, the grounds go over evenly and the words turn in the middle, quickly, so that they can be read before and after.
- For who turns it on, the windows that are not used are 28 % darker, which goes over from one to the next in 180 ms. One that fills the screen never is.
- A visual alert in place of a sound is a soft wash of the theme's text colour up to 40 % over 400 ms (at most once a second, never red), or a still border of 6 at 50 % when animations are off, around the asking window or the whole screen.
- The numbers of a style are springs (`styles.rs`): how quick, how damped, how much of its speed it starts with, and after how long. What turns back half way
  keeps its place and its speed. A new surface gets a plan in each style, not a movement of its own.
- Coming is a little slower than going. Nothing takes longer than about a quarter of a second, and nothing can only be done once it rests.
- With a leaf of the panel open, a press on another button of the panel opens that one at once. It never only closes the first.
- A submenu comes from the edge it shares with its menu. From one to the next, the old one goes as the new one comes, and their menu does not move.
- A click outside closes a menu with all its submenus and does nothing else, wherever it lands. Only the buttons of the panel take it as their own.
- A menu grows out of the button that opened it, and returns there wherever the pointer is by then. A window put away goes into its button.
- What comes among others waits for the room it needs, and what goes is gone before the others close over it: words never lie on words.
- The tab that is shown lies over all others while it moves.
- **The tab that is shown is part of the page.** It has the ground of the page and no line between them: the line of 1 along the page runs up around the tab, over corners of 8 and two feet of
  8, and glides with it (`Moving::OpenTab`). Tabs begin 4 below the edge of the window, and beside a sidebar where the page begins, so that the line of the sidebar runs straight up into the first;
  above the sidebar stands the name of the app. The others have no ground, only a line of 14 between two that rest. Pointed at, one has 7 % of the text, 5 from its sides and 4 from its top and the page, so that
  the cross in it has 3 on every side.
- The shown tab is open, 150 to 220 wide, and every other is folded towards its icon, 30 to 168 wide and all alike. No name decides a width, and the sum
  of the widths stays when another tab is shown, so the pressed tab stays under the pointer.
- A name that does not fit fades out over 16 and is told in full below the bar. It never ends in "…", so nothing changes while a tab opens.
- Where an app lets its tabs stand at the side, they are rows of 34, or of 46 with a second line or a bar of progress below the name, 2 apart. The one that is shown has its ground tinted in the accent and its cross,
  and all else a tab does on the bar it does here. The bar then says the name of what is shown.
- Where the tabs no longer fit folded, the bar scrolls and an arrow beside the plus lists them all. A tab whose file or folder takes longer than 0.15 s says so in
  the place of its icon, never sooner, so that nothing flickers.
- A tab pulled off its bar becomes a small window around itself, the tab staying under the pointer. Over a bar it folds back into a tab, and a gap as wide as
  it opens there.
- **Minimize, Maximize and Close** are 42 wide, as high as the title bar and reach into its corner without a gap, so that Close is hit in the corner of the screen. Pointed at, their ground
  takes 8 % of the text, Close 20 % of `danger` with its cross in `danger`; held down 20 and 32 %.
- Where a tab was closed, the next one's cross comes to lie. Widths are kept until the pointer leaves the bar.
- Springs go at the speed chosen in the settings, as all motion does. In a pile, what stays closes up and what comes waits until there is room.
- Words that a mark glides over change their colour where the mark is, not all at once (`on_what_glides`).
- What is dragged or slid is under the finger in the same frame, without a spring. The place it would take is shown and glides. A list scrolls along
  while something carried in it is held at its edge or beyond it, the faster the further.
- Only what works moves by itself (`Working`), and only while it is seen. At rest nothing draws.

## Words

- Short, plain English that anybody understands, as one would say it. No jargon, no codes, no "successfully", no "please", no exclamation marks.
- The word that Windows, macOS, KDE and GNOME use, wherever there is one: Rename, Delete permanently, Eject, Mute, Extract, Snap, Always on top, Hot corners,
  No results. Never a paraphrase of it, such as "Give it another name", "Let it go" or "Nothing is called that".
- People use "apps" and are "users". Something is "selected", "saved", "blocked" or "not responding", and a field that failed is a "Wrong password".
- A label names the setting in a few words ("Focus delay"), and the line below it says what it does ("How long the pointer must rest on a window").
- Only the first letter of a label is large: "Do not disturb". A label has no full stop, a sentence has one.
- Say what is and what it does for the person: "Turn on Wi-Fi to see networks."
- What a service, the kernel or another program says in its own words (`br-connection-create-socket`) goes to the log. The person reads a sentence of ours that
  names what failed and says what to do.
- Buttons are verbs. A question can be answered by the words on its buttons.
- No sentence is written in the code. It lies in the catalogue of its crate, in English: [LANGUAGES.md](LANGUAGES.md) says how.
- A number and its unit stay on one line ("43 °C", "47 MB/s"), wherever a text breaks.
- A count on a badge ends at "99+". Where there is no room for it, it is "99", and a dot on what is narrower still.
- Numbers as people write them: "68 %", "3 h 40 min", "From 20:00", in the person's own hours and dates.
- Real names of programs, devices and fonts. Never a number, path or bus name where a name is known.

## Keys and reach

- Everything is reached with the keyboard: Tab goes on, arrows move within, Enter does, Esc goes one step back and then closes.
- What is opened to be typed in has the keys at once. Where something was typed, Esc clears it first.
- A second press that follows within a double click is taken as the same one where it would undo the first, as with an app that begins.
- A search that has the keys keeps them, with its edge and its caret, while what lies beside it is pressed. Letters go on to it, and the arrows, Tab, Enter and Space go on from what was pressed.
- Everything that is pressed is at least 28 high and as wide as it looks, up to the edge of the screen where it lies there.
- Contrast is held by `Wear` (7 for text, 4.6 for quiet text). Mixing a tone by hand gives that up, so try it in light as well.

## Before it is done

- [ ] Built from elements of the toolkit; a new one is in the gallery too.
- [ ] No colour, length or font of its own that is not from `Wear` and `Measure`.
- [ ] Looked at in dark and light, with another accent, at 1, 1.25 and 2, and with text at 1.5. `VDE_PICTURED_AT=1.25` draws the pictures of the tests at that scale.
- [ ] Looked at with nothing in it, with one thing, with very many, with very long names, while it works and after it failed.
- [ ] Pointed at, held down, chosen, used with the keyboard alone.
- [ ] Opened and closed while the pointer moved elsewhere.
- [ ] Every sentence read once as if by somebody who never saw a computer from inside.
- [ ] A picture of it beside the panel, the settings and a notification: it could be by the same hand.

A new surface, or a new look for one, is drawn first and chosen by the person: two or three designs that truly differ, as pictures at their real
size in dark and light with believable names in them, and the same states in each.
