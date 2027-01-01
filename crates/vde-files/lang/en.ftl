error-no-home = no folder was named, and HOME does not name one
error-not-kept = the favorites could not be kept
error-view-not-kept = how files are shown could not be remembered
error-orders-not-kept = the order of this folder could not be remembered
error-not-asked = what is to be chosen was not understood
error-not-answered = what was chosen could not be told

app-about = Browses your folders, drives and shares.

admin-look-into = Only the administrator may look into { $name }
admin-do-that = Only the administrator may do that
admin-offer-body = Everything done in this window is done as the administrator until you stop it.
admin-begin = Be the administrator
admin-stop = Stop being the administrator
admin-banner = You are the administrator: what you change here may break this computer
admin-cut-off = The administrator's work was cut off

place-desktop = Desktop
place-documents = Documents
place-downloads = Downloads
place-music = Music
place-pictures = Pictures
place-videos = Videos
place-public = Public
place-home = Home
place-bin = Trash
place-this-computer = This computer

drive-let-go = { $name } is let go
drive-can-take-out = { $name } can be taken out now
drive-let-it-go = Let it go
drive-take-out-safely = Take it out safely
drive-format-memory = Held in memory
drive-format-windows = A share of Windows
drive-label = Drive
drive-formatted-as = Formatted as
drive-device = Device
drive-mounted-at = Mounted at
drive-access = Access
drive-read-only = Can only be read
drive-read-write = Can be read and written
drive-not-mounted = Not mounted
drive-name-hint = A name for this drive
drive-password-of = The password of { $name }
drive-open-it = Open it

share-on = { $share } on { $host }
share-connect = Connect to a share
share-waiting = Waiting for an answer…
share-asks-who = { $host } asks who you are
share-empty = It shares nothing with you.
share-wrong-login = That name and password do not open it
share-let-go = { $name } is let go
share-password = Password
share-address-hint = smb://computer/share or sftp://computer
computer-lost = The connection to { $host } was lost
computer-over-ssh = Open its files over SSH

menu-open-in-new-tab = Open in a new tab
menu-open-a-terminal = Open a terminal here
menu-open-with-more = Open with…
menu-another-program-more = Another program…
menu-put-back = Put back
menu-delete-for-good-more = Delete for good…
menu-rename-more = Give it another name…
menu-rename-all-more = Give them other names…
menu-move-to-bin = Move to the trash
menu-copy-paths =
    { $count ->
        [one] Copy the path
       *[other] Copy the paths
    }
menu-copy-folder-path = Copy the path of this folder
menu-properties = Properties
menu-empty-bin-more = Empty the trash…
menu-new-folder-more = New folder…
menu-new-file-more = New file…
menu-new-tab = New tab
menu-sort-by-more = Sort by…
menu-show-hidden = Show hidden files
menu-hide-hidden = Hide hidden files
menu-icons = Icons
type-a-path = Type a path
menu-list = List
menu-a-list = A list
menu-how-shown-more = How files are shown…
menu-how-shown = How files are shown
menu-other-way-around = The other way around
menu-folders-first = Folders first
menu-sort-own = Sort this folder on its own
menu-add-favourite = Add to the favorites
menu-remove-favourite = Remove from the favorites

sort-name = Name
sort-size = Size
sort-kind = Kind
sort-changed = Changed
sort-created = Created
detail-permissions = Permissions
detail-owner = Owner

settings-shown-as = Shown as
settings-icon-size = Size of the icons
settings-row-size = Size of the rows
settings-list-icons = Icons in a list
settings-previews = Previews of pictures
settings-hidden = Hidden files
settings-hidden-about = Shown fainter than the others
settings-sorted-by = Sorted by
settings-sorted-by-about = Where a folder has none of its own
settings-group-files = Files and folders
settings-group-order = Order
settings-group-text = Text
settings-all = All settings of Files

toolbar-type-path = Type a path
toolbar-find-in = Find in { $name }
toolbar-stop-finding = Stop finding
toolbar-find-in-folder = Find in this folder
toolbar-back = Back
toolbar-forward = Forward
toolbar-folder-above = The folder above

group-places = Places
group-favourites = Favorites
group-drives = Drives

folder-none-found = Nothing here is called that
folder-empty = This folder is empty
folder-empty-about = Drag files here, or make something with a right click
bin-empty = The trash is empty
bin-empty-about = What you throw away waits here until you empty it
folder-only-hidden = This folder holds only hidden files
folder-only-hidden-about = Ctrl+H shows them
folder-reading = Reading…

kind-broken-link = Broken link
kind-link-to = Link to { $kind }

status-chosen = { $chosen-count } of { $whole-count } chosen
status-chosen-size = { $chosen-count } of { $whole-count } chosen · { $size }
status-free = { $size } free
status-used-of = { $used } of { $whole }
properties-used = Used
status-empty-bin = Empty the trash
taken-copied =
    { $count ->
        [one] { $count } item copied
       *[other] { $count } items copied
    }
taken-cut =
    { $count ->
        [one] { $count } item cut
       *[other] { $count } items cut
    }
status-percent = { $percent } %

command-new-folder = New folder
command-new-file = New file
command-rename = Give it another name
command-rename-all = Give them other names
command-delete-for-good = Delete for good
command-go-back = Go back
command-go-forward = Go forward
command-go-above = Go to the folder above
command-read-again = Read this folder again
command-close-tab = Close the tab
command-next-tab = Next tab
command-previous-tab = Previous tab
command-show-icons = Show icons
command-show-list = Show a list
command-larger = Larger
command-smaller = Smaller
command-usual-size = Default size
command-complete-path = Complete the path
command-stop-typing = Stop typing
command-choose-nothing = Choose nothing

open-many-title = Open { $count } things at once?
open-many-accept = Open them

opening-one-with = Open { $name } with
opening-many-with = Open { $count } files with
opening-made-for-it = Made for it
opening-all-programs = All programs
opening-always-folders = Always open folders with it
opening-always-kind = Always, for every { $kind }

naming-anew = A new name for { $name }
naming-folder = Name the new folder
naming-file = Name the new file
naming-default-folder = New folder
naming-default-file = New file.txt
naming-hint = A name
naming-too-long = That name is too long
naming-done = Done

renaming-heading = New names for { $count } things
renaming-replace = Replace text
renaming-add = Add text
renaming-number = Number them
renaming-sought = Text in the names
renaming-instead = Text instead
renaming-before = Before the name
renaming-after = After the name
renaming-called = Name
renaming-first = First number
renaming-done = Give them these names
renaming-nowhere = None of the names has this text in it. Capital letters count.
renaming-no-name = A name cannot be empty and has no “/” in it
renaming-too-long =
    { $count ->
        [one] { $count } name would be too long
       *[other] { $count } names would be too long
    }
renaming-taken =
    { $count ->
        [one] { $count } name is taken already
       *[other] { $count } names are taken already
    }

clashing-one = { $name } is there already
clashing-many = { $count } of these are there already
clashing-and-more = and { $count } more
clashing-about = Folders are joined unless both are kept. What is replaced goes to the trash.
clashing-leave =
    { $count ->
        [one] Leave it
       *[other] Leave those
    }
clashing-replace = Replace
clashing-keep-both = Keep both

troubles-heading = { $count } things could not be done
troubles-well = Well

drop-move = Move here
drop-copy = Copy here
drop-link = Link here
drop-nothing = Nothing

delete-one = Delete { $name } for good?
delete-many = Delete { $count } things for good?
delete-about = This cannot be undone.
undo-nothing = There is nothing to undo
redo-nothing = There is nothing to do again
gone-now = That is not there any more

leave-title = Something is still going on
leave-about = It can go on without this window. What is half done is taken back if you stop it.
leave-going-on = Keep going
leave-accept = Stop and close
behind-copied = Copied to { $folder }
behind-moved = Moved to { $folder }
behind-unpacked = Unpacked to { $folder }
behind-packed = Packed in { $folder }
behind-deleted = Deleted for good
behind-done = Done
behind-items = { $count ->
    [one] 1 item
   *[other] { $count } items
}
behind-failed = Not everything went well
behind-needs-an-answer = Files needs an answer
behind-look = Look
behind-of = { $done } of { $whole }
behind-left-a-moment = Less than a minute left
behind-left-minutes = { $count } min left
behind-left-hours = { $count } h left

unbinned-one = { $name } cannot be put in the trash
unbinned-many = { $count } things cannot be put in the trash
unbinned-about = Delete it for good instead? This cannot be undone.

no-bin-one = There is no trash for the { $name } that is there
no-bin-many = There is no trash for { $count } of those that are there
no-bin-about = Replace it for good? What was there cannot be brought back.

choose-choose = Choose
choose-write-over-title = Write over { $name }?
choose-write-over-about = What it holds now is lost.
choose-write-over-accept = Write over it
choose-name-hint = A name for the file
choose-else-asked = What else is asked
choose-files-count =
    { $count ->
        [one] { $count } file
       *[other] { $count } files
    }

today-at = Today, { $time }
yesterday-at = Yesterday, { $time }
date-at = { $date }, { $time }
short-date-at = { $date } { $time }

properties-tab-general = General
properties-tab-permissions = Permissions
properties-tab-details = Details
properties-things = { $count } things
properties-folders-and-files =
    { $folder-count ->
        [one] { $folder-count } folder
       *[other] { $folder-count } folders
    } and { $file-count ->
        [one] { $file-count } file
       *[other] { $file-count } files
    }
properties-folders-count =
    { $count ->
        [one] { $count } folder
       *[other] { $count } folders
    }
properties-files-count =
    { $count ->
        [one] { $count } file
       *[other] { $count } files
    }
properties-of-kind = { $summary }, { $kind }
properties-of-several-kinds = { $summary }, of several kinds
properties-where = Where
properties-several-places = Several places
properties-counting = Counting
properties-still-counting = Still counting
properties-holds = Holds
properties-holds-summary = { $files }, { $folders }
properties-size-so-far = { $size } so far
properties-opens-with = Opens with
properties-another-program = Another program…
properties-run-on-double-click = Run on double click
properties-run-on-double-click-about = Also on Enter. Off, a script only opens as text
run-not-allowed = { $name } was not run. To run it, switch on “Run on double click” in its properties
properties-nothing-yet = Nothing yet
properties-several-people = Several people
properties-owner-you = { $name } (you)
properties-several-groups = Several groups
properties-something-else = Something else
properties-differs = Differs
properties-group = Group
properties-in-numbers = In numbers
properties-everyone-else = Everyone else
properties-apply-inside = Apply to everything inside
properties-apply-inside-about = Give it all the same permissions
properties-apply-more = Apply…
properties-apply = Apply
properties-apply-title = Give everything inside the same permissions?
properties-apply-title-about = Every file and folder in it is changed.
properties-advanced = Advanced
properties-run-as-program = Run as a program
properties-changed-for-all =
    { $count ->
        [2] What you change here is changed for both.
        [3] What you change here is changed for all three.
        [4] What you change here is changed for all four.
        [5] What you change here is changed for all five.
        [6] What you change here is changed for all six.
        [7] What you change here is changed for all seven.
        [8] What you change here is changed for all eight.
        [9] What you change here is changed for all nine.
        [10] What you change here is changed for all ten.
       *[other] What you change here is changed for all { $count }.
    }
properties-points-to = Points to
properties-file = File
properties-dimensions = Dimensions
properties-camera = Camera
properties-lens = Lens
properties-exposure = Exposure
properties-taken = Taken
properties-picture = Picture
properties-artist = Artist
properties-album = Album
properties-length = Length
properties-film = Video
properties-music = Music
properties-program = Program
properties-version = Version
properties-comes-from = Comes from
properties-from-package = The package { $name }
properties-from-flatpak = Flatpak, from { $remote }
properties-flatpak = Flatpak
properties-appimage = An AppImage
properties-last-opened = Last opened
properties-size-on-drive = Size on the drive
properties-free-on-it = Free on it
properties-lasting-seconds = { $seconds } s
properties-lasting-minutes-seconds = { $minutes } min { $seconds } s
properties-lasting-hours-minutes = { $hours } h { $minutes } min

media-lang-ar = Arabic
media-lang-bg = Bulgarian
media-lang-ca = Catalan
media-lang-cs = Czech
media-lang-da = Danish
media-lang-de = German
media-lang-el = Greek
media-lang-en = English
media-lang-es = Spanish
media-lang-et = Estonian
media-lang-fa = Persian
media-lang-fi = Finnish
media-lang-fr = French
media-lang-he = Hebrew
media-lang-hi = Hindi
media-lang-hr = Croatian
media-lang-hu = Hungarian
media-lang-id = Indonesian
media-lang-it = Italian
media-lang-ja = Japanese
media-lang-ko = Korean
media-lang-lt = Lithuanian
media-lang-lv = Latvian
media-lang-nl = Dutch
media-lang-no = Norwegian
media-lang-pl = Polish
media-lang-pt = Portuguese
media-lang-ro = Romanian
media-lang-ru = Russian
media-lang-sk = Slovak
media-lang-sl = Slovenian
media-lang-sr = Serbian
media-lang-sv = Swedish
media-lang-ta = Tamil
media-lang-th = Thai
media-lang-tr = Turkish
media-lang-uk = Ukrainian
media-lang-vi = Vietnamese
media-lang-zh = Chinese

scope-here = This folder only
scope-below = Folders below too
scope-inside = Inside files too
column-folder = Folder
menu-show-in-folder = Show in its folder
command-find-inside = Find inside files too
found-count = { $found-count } found
found-looking = Looking… { $found-count } found
found-most = The first { $found-count } found are shown. Type more to narrow it down.
found-in = In { $folder }
folder-looking = Looking…
folder-none-found-below = Nothing here or below is called that
folder-none-found-inside = Nothing here or below is called that or says it
share-remember = Remember the password
share-kept-wrong = The password that was kept no longer works
share-not-kept = The password was not kept. { $why }

checksum-heading = Checksums
checksum-work-out = Work them out
checksum-working = Working them out
checksum-kinds = MD5, SHA-256 and more

side-open = Two folders beside each other
side-close = Show only this folder
side-close-this = Close this one
side-open-here = Open beside this folder
side-turn = Go to the other folder
side-copy = Copy to the other folder
side-move = Move to the other folder
menu-look-inside = Look inside
menu-unpack-here = Unpack here
menu-unpack-to-more = Unpack to…
menu-pack-more = Pack…
unpack-to-title = Unpack into which folder?
unpack-to-failed = The folders could not be shown
unpack-done = Unpack
unpack-password-of = Password for { $name }
unpack-wrong-password = That password is wrong
pack-one = Pack { $name }
pack-many =
    { $count ->
        [one] Pack { $count } thing
       *[other] Pack { $count } things
    }
pack-name = Name
pack-done = Pack
pack-default-name = Archive
menu-what-fills-it = What fills it
menu-hidden-last = Hidden files last
side-hide = Hide from the sidebar
side-edit-more = Edit the sidebar…
side-is-hidden = Hidden from the sidebar
side-show-again = Show
settings-group-side = Sidebar
settings-group-menu = Right-click menu
