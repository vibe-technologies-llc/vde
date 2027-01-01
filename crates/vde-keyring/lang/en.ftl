keyring = Keyring
keyring-about = Manage saved passwords and keys, and which apps can read them.
opened = Unlocked
lock-now = Lock now
lock-with-the-screen = Lock with the screen
lock-after-resting = Lock when idle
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
ask-before-programs-read = Ask before apps read passwords
save-a-copy = Create encrypted backup…
bring-back-a-saved-copy = Restore backup…

search-the-keyring = Search keyring
programs = Apps
keyrings = Keyrings
new-keyring = New keyring
lately = Recent
login = Login
until-you-log-out = Until you log out
unknown-program = Unknown app

keeps-things =
    { $count ->
        [one] { $count } item saved
       *[other] { $count } items saved
    }
keeps-nothing = No saved items
keeps-nothing-and-may-read =
    { $count ->
        [one] No saved items, can read { $count } item of other apps
       *[other] No saved items, can read { $count } items of other apps
    }
what-it-keeps = Saved items
allowed-for-good = Always allowed
kept-by-and-allowed = Saved by { $program } · allowed { $when }
what-it-may-read = Access to other apps' items
ask = Ask
always = Always
never = Never
what-the-rules-mean = Ask applies to items of other apps. Never blocks everything.
place-of-the-app = App location
place-of-the-app-about = If { $program } was moved, select its new location. It keeps its items and permissions.
change-the-place = Change…
choose-another-file = Choose file…
choose-the-app = Choose an app
not-an-app = This file is not an app
move-the-app-title = Change app location
move-the-app = Transfer the items and permissions of { $program } to { $other }?
was-at = From: { $place }
is-now-at = To: { $place }
move-it = Transfer
own-keys = Keys of sandboxed apps
own-keys-about = Encrypts the app’s own files
forget-ellipsis = Delete…
forget-the-own-title = Delete key
forget-the-own = Delete the key of { $program }?
forget-the-own-about = The app can no longer open the files it encrypted with this key. It gets a new key when it needs one.
who-came-for-its-things = Access history
nobody-came = No app has accessed them yet
nothing-was-asked = No activity yet
nothing-was-asked-about = Apps that read passwords are listed here
read-one = { $program } read an item
asked-for-one = { $program } requested an item

entry-line = { $ring } · modified { $changed } · last read { $read }
entry-line-unread = { $ring } · modified { $changed } · never read
read-today = Last read today at { $time }
read-yesterday = Last read yesterday at { $time }
read-at = Last read { $when }
not-read-yet = Never read
today-at = today at { $time }
yesterday-at = yesterday at { $time }
day-at = { $day } at { $time }
today-comma = Today, { $time }
yesterday-comma = Yesterday, { $time }
day-comma = { $day }, { $time }

secret = Password
show-secret = Show password
shown-but-not-told = Visible on the screen, hidden from other apps
hide-secret = Hide password
change = Change
copy-secret = Copy password
not-text = This is binary data and cannot be shown or copied.
new-secret = New password
will-use-this = { $program } will use this from now on.
change-secret = Change password…
rename-ellipsis = Rename…
rename-entry = Rename
keep-the-name = Save name
leave-the-name = Cancel renaming
more = More
fold = Collapse
unfold = Expand
also-read-by = Other apps with access
allowed-since = since { $when }
take-back = Revoke
made-by = Created by { $program } on { $when }
remove = Delete
move-to = Move to
move-to-another-keyring = Move to another keyring
chosen-count =
    { $count ->
        [one] { $count } selected
       *[other] { $count } selected
    }

secret-copied = Password copied
leaves-the-clipboard = Removed from the clipboard in { $seconds } s
clear-now = Clear now
removed-one = “{ $name }” deleted
removed-many =
    { $count ->
        [one] { $count } item deleted
       *[other] { $count } items deleted
    }

which-read-what = Which apps read which items, and what was blocked
all = All
refused = Blocked
read-by = Read by { $program }
program-asked = Requested by { $program }
you-said-no = Denied by you
set-to-never = Set to never
nothing-refused = Nothing was blocked

the-usual-keyring =
    { $count ->
        [one] Default keyring · { $count } item
       *[other] Default keyring · { $count } items
    }
a-keyring =
    { $count ->
        [one] { $count } item
       *[other] { $count } items
    }
for-every-keyring = All keyrings
opens-when-you-sign-in = Unlock at login
with-the-password-of-this-computer = Uses your login password
when-nothing-was-touched = When the computer is not used for a while
a-locked-copy = Encrypted backup
a-locked-copy-about = One file with all keyrings, protected by a password
save-ellipsis = Create…
bring-back-ellipsis = Restore…
this-keyring = This keyring
usual-keyring = Default keyring
programs-keep-new-things-here = Apps save new items here
gone-at-log-out = Items in this keyring are deleted when you log out and are never written to disk.
remove-keyring = Delete keyring…
make-it-the-usual-one = Make default

found-count =
    { $count ->
        [one] { $count } found
       *[other] { $count } found
    }
found-in-one = In { $ring }.
found-in-two = In { $first } and { $second }.
found-in-several = In several keyrings.
nothing-called = No results for “{ $query }”
searched-everywhere = All keyrings were searched.
clear-search = Clear search

locked-title = The keyring is locked
locked-about = Enter your login password to unlock it.
password = Password
locks-both =
    { $count ->
        [one] Locks with the screen and after { $count } minute of inactivity.
       *[other] Locks with the screen and after { $count } minutes of inactivity.
    }
locks-with-the-screen = Locks with the screen.
locks-after-rest =
    { $count ->
        [one] Locks after { $count } minute of inactivity.
       *[other] Locks after { $count } minutes of inactivity.
    }
not-the-password = Wrong login password
a-moment = Unlocking…
cannot-check = The password cannot be checked on this computer.
former-title = Your password has changed
former-about = Enter your old password once to update the keyring.
former-password = Old password
not-the-former-password = Wrong old password
start-a-new-keyring = Create new keyring
old-one-is-put-aside = The old keyring is kept as a backup.

nothing-kept-title = No saved items
nothing-kept-about = Passwords and keys saved by apps appear here.
bring-back-a-copy-button = Restore backup
open-and-locks-with-the-screen = The keyring is unlocked. It locks with the screen.
open-now = The keyring is unlocked.

another-file-was-put-there = The keyring file was replaced by an older or different version. Recently saved passwords may be missing.
file-of-the-day-before-was-used = The keyring file was damaged or missing, so an automatic backup was restored. Recently saved passwords may be missing.
another-app-answers = { $name } manages saved passwords instead of this keyring. To use this one, close { $name } and turn off its autostart.
dismiss = Dismiss
will-not-open = The keyring could not be opened. Its file is damaged.
bring-back-a-copy = Restore backup
nothing-to-show = Nothing to show
is-of-a-newer-version = The keyring could not be opened. It was saved by a newer version of VDE.
file-not-reached = The keyring could not be opened. Its file cannot be read.
file-left-as-it-was = The file was not changed, so no more data is lost.

unreachable-title = The keyring is not available
unreachable-about = The keyring service is not responding.
not-verified-title = The keyring could not be verified
not-verified-about = Another app may be answering in its place, so nothing was sent to it. Sign out and sign in again to restore it.
try-again = Try again
reaching = Connecting to the keyring…

new-keyring-about = It is unlocked with your login password.
make-keyring = Create
keyring-name = Keyring name
remove-keyring-title = Delete keyring
remove-the-keyring = Delete the keyring “{ $name }”?
remove-the-keyring-about =
    { $count ->
        [one] { $count } item will be permanently deleted. Apps that need it will ask you to sign in again.
       *[other] { $count } items will be permanently deleted. Apps that need them will ask you to sign in again.
    }
remove-the-empty-keyring-about = It is empty.
remove-for-good = Delete permanently
save-a-copy-title = Create encrypted backup
save-a-copy-about = You need this password to restore the backup.
copy-password = Backup password
once-more = Confirm password
the-passwords-differ = The passwords do not match
bring-back-title = Restore backup
bring-back-about = Enter the password of { $file }.
bring-back = Restore
login-password = Login password
bring-back-over-about = Your login password will unlock the restored keyring. The old file is kept.
not-the-copy-password = Wrong backup password
not-a-copy = This file is not a keyring backup.
copy-file-name = Keyring backup.vde-keyring
choose-where-to-save = Save encrypted backup
choose-the-copy = Choose a backup

copy-saved = Backup created
copy-not-saved = The backup could not be created: { $why }
brought-back =
    { $count ->
        [one] { $count } item restored
       *[other] { $count } items restored
    }
not-brought-back = The backup could not be restored: { $why }
not-done = This did not work: { $why }
the-keyring-is-locked = The keyring is locked.
it-is-gone = It no longer exists.
not-understood = The keyring sent an invalid answer.
no-file-chooser = The file dialog could not be opened: { $why }

bring-over-from = Import passwords from { $desktop }
bring-over-from-ellipsis = Import passwords from { $desktop }…
bring-over-from-about = Enter the password that protects them in { $desktop }. Usually it is your login password. Nothing is changed in { $desktop }.
bring-over-without-a-password = { $desktop } saves these without a password, so none is needed. Nothing is changed in { $desktop }.
keeps-passwords-too = { $desktop } has saved passwords too
stays-as-it-is = Import them into this keyring. Nothing is changed in { $desktop }.
bring-over-ellipsis = Import…
bring-over = Import
wallet = Wallet
not-the-wallet-password = Wrong password
sealed-with-gnupg = This wallet is encrypted with a GnuPG key and cannot be imported.
wallet-not-read = It could not be read: { $why }
found-in-the-wallet =
    { $count ->
        [0] It is empty.
        [one] It contains { $count } item.
       *[other] It contains { $count } items.
    }
there-already =
    { $count ->
        [one] { $count } item is already in your keyring and is skipped.
       *[other] { $count } items are already in your keyring and are skipped.
    }
would-come-over =
    { $count ->
        [one] { $count } item will be imported.
       *[other] { $count } items will be imported.
    }
asked-when-a-program-reads-them = You will be asked the first time an app wants to read one of them.
comes-over = Importing…
came-over =
    { $count ->
        [one] { $count } item imported
       *[other] { $count } items imported
    }
not-come-over = Nothing was imported: { $why }
