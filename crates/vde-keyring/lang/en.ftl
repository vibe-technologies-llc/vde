keyring = Keyring
keyring-about = Shows what programs keep in your keyring and who may read it.
opened = Open
lock-now = Lock now
lock-with-the-screen = Lock with the screen
lock-after-resting = Lock after resting
rest-never = Never
rest-minutes =
    { $count ->
        [one] { $count } minute
       *[other] { $count } minutes
    }
rest-hours =
    { $count ->
        [one] { $count } hour
       *[other] { $count } hours
    }
ask-before-programs-read = Ask before programs read
save-a-copy = Save a locked copy…
bring-back-a-saved-copy = Bring back a saved copy…

search-the-keyring = Search the keyring
programs = Programs
keyrings = Keyrings
new-keyring = New keyring
lately = Lately
login = Login
until-you-log-out = Until you log out
unknown-program = Unknown program

keeps-things =
    { $count ->
        [one] Keeps { $count } thing
       *[other] Keeps { $count } things
    }
keeps-nothing = Keeps nothing of its own
keeps-nothing-and-may-read =
    { $count ->
        [one] Keeps nothing of its own, and was allowed to read { $count } thing
       *[other] Keeps nothing of its own, and was allowed to read { $count } things
    }
what-it-keeps = What it keeps
allowed-for-good = Allowed for good
kept-by-and-allowed = Kept by { $program } · allowed { $when }
what-it-may-read = What it may read
when-it-wants-to-read = When it wants to read something
ask = Ask
always = Always
never = Never
what-the-rules-mean = Ask: for what others made. Never: for everything.
who-came-for-its-things = Who came for its things
nobody-came = Nobody came for them yet
nothing-was-asked = Nothing was asked for yet
nothing-was-asked-about = A program that reads a secret is listed here
read-one = { $program } read one
asked-for-one = { $program } asked for one

entry-line = In { $ring } · changed { $changed } · read { $read }
entry-line-unread = In { $ring } · changed { $changed } · never read
read-today = Read today at { $time }
read-yesterday = Read yesterday at { $time }
read-at = Read { $when }
not-read-yet = Not read yet
today-at = today at { $time }
yesterday-at = yesterday at { $time }
day-at = { $day } at { $time }
today-comma = Today, { $time }
yesterday-comma = Yesterday, { $time }
day-comma = { $day }, { $time }

secret = Secret
show-secret = Show secret
shown-but-not-told = Shown on the screen, not told to other programs
hide-secret = Hide secret
change = Change
copy-secret = Copy secret
not-text = This is not text, so it cannot be shown or copied.
new-secret = New secret
will-use-this = { $program } will use this from now on.
change-secret = Change secret…
rename-ellipsis = Rename…
rename-entry = Rename
keep-the-name = Keep the name
leave-the-name = Leave the name as it was
more = More
fold = Close
unfold = Open
also-read-by = Also read by
allowed-since = since { $when }
take-back = Take back
made-by = Made by { $program } on { $when }
remove = Remove
move-to = Move to
move-to-another-keyring = Move to another keyring
chosen-count =
    { $count ->
        [one] { $count } chosen
       *[other] { $count } chosen
    }

secret-copied = Secret copied
leaves-the-clipboard = Leaves the clipboard in { $seconds } s
clear-now = Clear now
removed-one = Removed “{ $name }”
removed-many =
    { $count ->
        [one] Removed { $count } thing
       *[other] Removed { $count } things
    }

which-read-what = Which program read what, and what was refused
all = All
refused = Refused
read-by = Read by { $program }
program-asked = { $program } asked
you-said-no = You said no
set-to-never = Set to never
nothing-refused = Nothing was refused

the-usual-keyring =
    { $count ->
        [one] The default keyring · { $count } thing
       *[other] The default keyring · { $count } things
    }
a-keyring =
    { $count ->
        [one] { $count } thing
       *[other] { $count } things
    }
for-every-keyring = For every keyring
opens-when-you-sign-in = Opens when you sign in
with-the-password-of-this-computer = With the password of this computer
when-nothing-was-touched = When nothing was touched for a while
a-locked-copy = A locked copy
a-locked-copy-about = One file with every keyring, which opens only with a password
save-ellipsis = Save…
bring-back-ellipsis = Bring back…
this-keyring = This keyring
usual-keyring = Default keyring
programs-keep-new-things-here = Programs keep new things here
gone-at-log-out = What is kept here is gone once you log out, and is never written down.
remove-keyring = Remove keyring…
make-it-the-usual-one = Make it the default

found-count =
    { $count ->
        [one] { $count } found
       *[other] { $count } found
    }
found-in-one = In { $ring }.
found-in-two = In { $first } and { $second }.
found-in-several = In several keyrings.
nothing-called = Nothing called “{ $query }”
searched-everywhere = Searched in every keyring.
clear-search = Clear the search

locked-title = The keyring is locked
locked-about = Open it with the password you sign in with.
password = Password
locks-both =
    { $count ->
        [one] It locks with the screen, and after { $count } minute of rest.
       *[other] It locks with the screen, and after { $count } minutes of rest.
    }
locks-with-the-screen = It locks with the screen.
locks-after-rest =
    { $count ->
        [one] It locks after { $count } minute of rest.
       *[other] It locks after { $count } minutes of rest.
    }
not-the-password = That is not this computer’s password.
a-moment = A moment…
cannot-check = The password cannot be checked on this computer.
former-title = Your password has changed
former-about = Type the former one once. The keyring then opens with the new one.
former-password = Former password
not-the-former-password = That is not the former password.
start-a-new-keyring = Start a new keyring
old-one-is-put-aside = The old one is put aside, not thrown away.

nothing-kept-title = Nothing is kept yet
nothing-kept-about = When a program keeps a password or a key, it shows up here.
bring-back-a-copy-button = Bring back a saved copy
open-and-locks-with-the-screen = The keyring is open. It locks with the screen.
open-now = The keyring is open.

will-not-open = The keyring could not be opened. Its file is damaged.
bring-back-a-copy = Bring back a copy
nothing-to-show = Nothing to show
file-left-as-it-was = The file was left as it is, so that nothing more is lost.

unreachable-title = The keyring cannot be reached
unreachable-about = The service that keeps it does not answer.
try-again = Try again
reaching = Looking for the keyring…

new-keyring-about = It opens with the password you sign in with.
make-keyring = Make keyring
keyring-name = Name of the keyring
remove-keyring-title = Remove keyring
remove-the-keyring = Remove the keyring “{ $name }”?
remove-the-keyring-about =
    { $count ->
        [one] The thing in it is gone for good. Programs that need it will ask you to sign in again.
       *[other] The { $count } things in it are gone for good. Programs that need them will ask you to sign in again.
    }
remove-the-empty-keyring-about = Nothing is in it.
remove-for-good = Remove for good
keep-it = Keep it
save-a-copy-title = Save a locked copy
save-a-copy-about = The copy opens only with the password you give it here.
copy-password = Password for the copy
once-more = Once more
the-passwords-differ = The two passwords differ.
bring-back-title = Bring back a saved copy
bring-back-about = Type the password of { $file }.
bring-back = Bring back
not-the-copy-password = That is not the password of this copy.
not-a-copy = This file is no copy of a keyring.
copy-file-name = Keyring copy.vde-keyring
choose-where-to-save = Save the locked copy
choose-the-copy = Choose a saved copy

copy-saved = The copy is saved
copy-not-saved = The copy was not saved: { $why }
brought-back =
    { $count ->
        [one] { $count } thing was brought back
       *[other] { $count } things were brought back
    }
not-brought-back = The copy was not brought back: { $why }
not-done = That was not done: { $why }
the-keyring-is-locked = The keyring is locked.
it-is-gone = It is not there any more.
not-understood = The answer of the keyring was not understood.
no-file-chooser = No file can be chosen: { $why }

bring-over-from = Bring passwords from { $desktop }
bring-over-from-ellipsis = Bring passwords from { $desktop }…
bring-over-from-about = Type the password that { $desktop } keeps them under. Mostly it is the one you sign in with. What { $desktop } keeps stays as it is.
bring-over-without-a-password = { $desktop } keeps these without a password, so none is needed. What { $desktop } keeps stays as it is.
keeps-passwords-too = { $desktop } keeps passwords here too
stays-as-it-is = Bring them into this keyring. Those of { $desktop } stay as they are.
bring-over-ellipsis = Bring over…
bring-over = Bring over
wallet = Which ones
not-the-wallet-password = This password does not open it.
sealed-with-gnupg = This wallet is locked with a GnuPG key and cannot be opened here.
wallet-not-read = It cannot be read: { $why }
found-in-the-wallet =
    { $count ->
        [0] Nothing is in it.
        [one] { $count } thing is in it.
       *[other] { $count } things are in it.
    }
there-already =
    { $count ->
        [one] { $count } is in your keyring already and stays as it is.
       *[other] { $count } are in your keyring already and stay as they are.
    }
would-come-over =
    { $count ->
        [one] { $count } comes over.
       *[other] { $count } come over.
    }
asked-when-a-program-reads-them = You are asked the first time a program wants to read one of them.
comes-over = Bringing them over…
came-over =
    { $count ->
        [one] { $count } thing came over
       *[other] { $count } things came over
    }
not-come-over = Nothing came over: { $why }
