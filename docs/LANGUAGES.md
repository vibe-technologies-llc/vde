# How VDE speaks, and how it learns another language

**Only English is offered now.** VDE spoke Arabic, German and Polish too, in translations made by a machine. They were taken out and lie in the
history, in the commit before the one that wrote this sentence. What they need is still here: their plurals, their numbers and the layout from right to
left. [Another language](#another-language) says how one is brought back.

Every sentence a person reads in VDE lies in a catalogue and not in the code. [DESIGN.md](DESIGN.md) says how the English sounds.

## Where the words are

- `crates/<crate>/lang/<language>.ftl` holds the words of one crate in one language, written in [Fluent](https://projectfluent.org).
- `build.rs` calls `vde-words-build`, which turns the catalogues into one Rust function for each message. The crate reaches them as `crate::words`.
- `vde_words::common` holds the words several crates share: `not_now`, `cancel`, `copy`, `today`, `items` and the like. Look there first.
- `Language::OFFERED` names the languages a person can have. While it is English alone, the settings and the first start do not ask for a language.
- `vde_words::settle` says which language is spoken: the one in `language` of the settings file, else the first that is offered in `LANGUAGE`, then
  `LC_ALL`, `LC_MESSAGES` or `LANG`. Instead of one that is not offered English is spoken, and the file keeps what it says. A program calls
  `vde_config::speak()` first of all in `main`. A change in the settings is heard at once, and what is on the screen is drawn anew. Until then
  English is spoken, which is what the tests hear.

## Writing a message

```
not-now = Not now

deleted =
    { $count ->
        [one] { $name } deleted
       *[other] { $count } files deleted
    }
```

`words::not_now()` gives a `&'static str`, so it fits wherever a name written in the code did. `words::deleted(3, "a.txt")` gives a `String`.

- A name is kebab-case and says what the message is for: `share-password-wrong`, not `error-3`. It is no word of Rust.
- **Variables are taken in the order of the alphabet**, so that rewording a sentence never swaps them.
- A variable is a count when it is called `$count` or ends in `-count`. It takes any whole number, is written with its groups apart, and is the only
  kind to choose a plural by. A number that is no count, such as a year, a port or a size in pixels, has another name.
- Any other variable takes whatever can be shown. One that a message chooses by, such as `{ $kind -> [file] … *[folder] … }`, takes a `&str`.
- Functions, attributes and comments are refused, and so is a translation with a message or a variable that English does not have.
- **A sentence is one message.** It is never put together from pieces in the code, and no ending is added to a word: each language orders and bends its
  own. Two sentences that differ in one word are two messages, unless that word is a name.
- Keys are called as they stand on a keyboard of the language. `keycaps.rs` of `vde-widgets` names every key that is drawn or
  told, and sentences use the same names. The file of settings keeps the English ones.
- Text that begins or ends with a space is written `{ " " }`.

A table in the code names a message without saying it, so that it follows the language: `const SIZES: [(fn() -> &'static str, u32); 2] =
[(words::slim, 36), (words::large, 60)];`

## What is not translated

- What the machine reads: keys of settings, identifiers, names of D-Bus, commands, paths and MIME types. A text that is shown and also compared, kept or
  used to find something again is split into an identifier that stays and a message that is shown.
- What is written for whoever repairs VDE: logs, what a program prints on its standard error, `--help`, panics. An error that a surface shows is
  translated: its `#[error("{}", words::…)]` asks the catalogue.
- Names: VDE, programs, fonts, devices, protocols, languages of programming.
- Tests. They hear English, and hold that the words are what they were.

## Numbers, days and sizes

- `vde_words::numbers()` writes and reads numbers as `LC_NUMERIC` has it: `whole`, `decimal`, `shortest` and `read`. What a person types is read
  by `read`, never by `parse`. What a file or a program reads stays with `format!` and `parse`.
- `vde_words::sized` tells a size in bytes, and `vde-dates` days and times as `LC_TIME` has them.
- Numbers, days and money follow the region of the system. Once more than one language is offered and one is chosen that the system is not in, they
  follow the chosen one.

## From right to left

Arabic is laid out from right to left. A program is laid out as ever, and what `vde-toolkit` hands to the renderer is turned about the middle of the
window as the last step, as the pointer is as the first. So nothing in between knows of it. What has its own direction, such as a field, the text of an
editor or a picture, keeps it and only changes place.

- **An island** is what keeps its direction. A field, an editor, a canvas and code are drawn between `Sketch::island_within` and `island_to`: what is drawn there is
  moved with the island and not turned, and the pointer is moved back the same way. Every field of `vde-widgets` is one by itself.
- **A field begins where its text is read from**: the first letter in it decides, and where there is none, as in an empty one, a number or a hidden
  password, the language of VDE does (`begins_at_the_right`).
- **What one draws or drags in** (`Element::stroked`) is an island too: a map of the screens, a field of colours, the picture a part is cut from.
  What only shows where things really stand, as the card of the second screen does, makes one by itself.
- **What lies over islands** says so with `Sketch::mainland`, as dialogs, the palette and what floats over a canvas do. Otherwise the pointer is
  taken for one in the island beneath.
- **The compositor** turns the title bars it draws around other programs, and the names under windows seen from above, by itself (`Order`), as it knows nothing of
  the toolkit.
- **A drag stays on the ground it began on**, inside an island or outside, wherever it goes.
- **Left and Right change places** where they move among elements, with Shift and Control too. They do not where text is typed, on a canvas, or with Alt or Super.
- **An icon that points along the line of reading** has its opposite in `mirror::icon`. Signs of playing stay as they are.

## Another language

1. Add it to `Language` in `vde-words`, with the forms of its counts, and to `LANGUAGES` in `vde-words-build`. Arabic, German and Polish are there.
2. Add `lang/<code>.ftl` to every crate that has a `lang`. For Arabic, German and Polish begin with those of the history
   (`git log --diff-filter=D -- 'crates/*/lang/*.ftl'` finds the commit that took them out). The English was reworded since they were made, so
   each message is read anew.
3. Add it to `Language::OFFERED`. The settings and the first start then ask for it, and `cargo nextest run -p xtask` says which messages are missing.
   Until then a catalogue may be unfinished, and what it lacks is said in English. The page "Region" of the settings is called "Language and region" again.
4. Add `Name[<code>]` and `Comment[<code>]` to the files in `packaging`, and its emoji with `cargo xtask emoji`.
5. Look at it in every program: German is often a third longer than English.
