error-no-home = no folder was given, and HOME is not set
error-not-kept = favorites could not be saved
error-view-not-kept = view settings could not be saved
error-orders-not-kept = the sort order of this folder could not be saved
error-not-asked = the request for the file dialog was not valid
error-not-answered = the selection could not be passed on

app-about = Browse folders, drives and network shares.

admin-look-into = You need administrator rights to open { $name }
admin-do-that = This needs administrator rights
admin-offer-body = Everything you do in this window will run as administrator until you exit administrator mode.
admin-begin = Continue as administrator
admin-stop = Exit administrator mode
admin-banner = Administrator mode: changes you make here can break your system
admin-cut-off = The administrator helper stopped unexpectedly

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

drive-let-go = { $name } unmounted
drive-can-take-out = { $name } can be removed safely now
drive-let-it-go = Unmount
drive-take-out-safely = Eject
drive-format-memory = In memory (tmpfs)
drive-format-windows = Windows share
drive-label = Drive
drive-formatted-as = File system
drive-device = Device
drive-mounted-at = Mounted at
drive-access = Access
drive-read-only = Read-only
drive-read-write = Read and write
drive-not-mounted = Not mounted
drive-name-hint = Drive name
drive-password-of = Password for { $name }
drive-open-it = Unlock

share-on = { $share } on { $host }
share-connect = Connect to server
share-waiting = Connecting…
share-asks-who = Sign in to { $host }
share-empty = No shared folders
share-wrong-login = Wrong user name or password
share-let-go = Disconnected from { $name }
share-password = Password
share-address-hint = smb://, nfs:// or sftp://computer
share-over-nfs = Open over NFS
share-kind-nfs = NFS
share-kind-both = SMB, NFS
nfs-read-only-owner = Read-only: this folder belongs to user ID { $owner } on the server, while yours is { $yours }.
nfs-read-only = Read-only: the server does not allow user ID { $yours } to change this folder.
nfs-exported-read-only = Read-only: the server shared this folder for reading only.
nfs-cannot-read-owner = Cannot open { $name }: on the server it belongs to user ID { $owner }, while yours is { $yours }.
nfs-cannot-read = Cannot open { $name }: the server does not allow user ID { $yours } to read it.
nfs-cannot-write-owner = Cannot change this folder: on the server it belongs to user ID { $owner }, while yours is { $yours }.
nfs-cannot-write = The server does not allow user ID { $yours } to change this NFS folder.
computer-lost = Connection to { $host } lost
computer-over-ssh = Open over SSH
phone-away = { $device } is away
phone-not-allowed = Turn on “Browse files from your computer” for this computer in the VDE app on { $device }.
phone-connecting = Connecting to { $device }…
phone-default-name = Phone

menu-open-in-new-tab = Open in new tab
menu-open-a-terminal = Open terminal here
menu-open-with-more = Open with…
menu-another-program-more = Other app…
menu-put-back = Restore
menu-delete-for-good-more = Delete permanently…
menu-rename-more = Rename
menu-rename-all-more = Rename…
menu-move-to-bin = Move to trash
menu-copy-paths =
    { $count ->
        [one] Copy path
       *[other] Copy paths
    }
menu-copy-folder-path = Copy path of this folder
menu-properties = Properties
menu-empty-bin-more = Empty trash…
menu-new-folder-more = New folder…
menu-new-file-more = New file…
menu-new-tab = New tab
menu-sort-by-more = Sort by…
menu-show-hidden = Show hidden files
menu-hide-hidden = Hide hidden files
menu-icons = Icons
menu-list = List
menu-a-list = List
menu-other-way-around = Reverse order
menu-folders-first = Folders first
menu-sort-own = Remember sorting for this folder
menu-add-favourite = Add to favorites
menu-remove-favourite = Remove from favorites

sort-name = Name
sort-size = Size
sort-kind = Type
sort-changed = Modified
sort-created = Created
detail-permissions = Permissions
detail-owner = Owner

settings-shown-as = View
settings-icon-size = Icon size
settings-list-icons = Icons in list view
settings-previews = Image previews
settings-photos-by-day = Photos by day
settings-photos-by-day-about = In folders that hold mostly pictures
settings-hidden = Show hidden files
settings-hidden-about = Hidden files are shown dimmed
settings-sorted-by = Sort by
settings-sorted-by-about = Used for folders without their own sorting
settings-group-files = Files and folders
settings-group-order = Sorting
settings-group-text = Text

toolbar-type-path = Enter a path
toolbar-find-in-folder = Search this folder
toolbar-back = Back
toolbar-forward = Forward

group-places = Places
group-favourites = Favorites
group-drives = Drives
group-folders = Folders

folder-none-found = No files found
folder-empty = This folder is empty
folder-empty-about = Drag files here or right-click to create something
bin-empty = Trash is empty
bin-empty-about = Deleted files stay here until you empty the trash
folder-only-hidden = This folder only contains hidden files
folder-only-hidden-about = Press Ctrl+H to show them
folder-reading = Loading…

kind-broken-link = Broken link
kind-link-to = Link to { $kind }

status-chosen = { $chosen-count } of { $whole-count } selected
status-chosen-brief = { $chosen-count } of { $whole-count }
status-chosen-size = { $chosen-count } of { $whole-count } selected · { $size }
status-all-size = { $items } · { $size }
status-free = { $size } free
status-used-of = { $used } of { $whole }
properties-used = Used
status-empty-bin = Empty trash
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

command-new-folder = New folder
command-sort = Sort
command-more = More
command-new-file = New file
command-rename = Rename
command-rename-all = Rename several files
command-delete-for-good = Delete permanently
command-go-back = Go back
command-go-forward = Go forward
command-go-above = Up one level
command-read-again = Refresh
command-close-tab = Close tab
command-next-tab = Next tab
command-previous-tab = Previous tab
command-show-icons = Icon view
command-show-list = List view
command-larger = Zoom in
command-smaller = Zoom out
command-usual-size = Reset zoom
command-complete-path = Complete path
command-stop-typing = Cancel typing
command-choose-nothing = Clear selection

open-many-title = Open { $count } items at once?
open-many-accept = Open all

opening-one-with = Open { $name } with
opening-many-with = Open { $count } files with
opening-made-for-it = Recommended apps
opening-all-programs = All apps
opening-always-folders = Always use this app for folders
opening-always-kind = Always use this app for { $kind }

naming-anew = Rename { $name }
naming-folder = New folder
naming-file = New file
naming-default-folder = New folder
naming-default-file = New file.txt
naming-hint = Name
naming-too-long = That name is too long
naming-done = OK

renaming-heading = Rename { $count } items
renaming-replace = Replace text
renaming-add = Add text
renaming-number = Number
renaming-sought = Find
renaming-instead = Replace with
renaming-before = Before the name
renaming-after = After the name
renaming-called = Name
renaming-first = Start at
renaming-done = Rename
renaming-nowhere = No name contains this text. Upper and lower case matter.
renaming-no-name = A name cannot be empty or contain “/”
renaming-too-long =
    { $count ->
        [one] { $count } name would be too long
       *[other] { $count } names would be too long
    }
renaming-taken =
    { $count ->
        [one] { $count } name already exists
       *[other] { $count } names already exist
    }

clashing-one = Replace “{ $name }”?
clashing-many = { $count } of these items already exist
clashing-and-more = and { $count } more
clashing-about-a-file = A file with this name is already in { $folder }.
clashing-about-a-folder = The folders are merged unless you keep both. Replaced files go to the trash.
clashing-about = Folders are merged unless you keep both. Replaced files go to the trash.
clashing-leave =
    { $count ->
        [one] Skip
       *[other] Skip these
    }
clashing-replace = Replace
clashing-in = In { $folder }
clashing-new = New file
clashing-existing = Existing file
clashing-keep-both = Keep both

troubles-not-deleted =
    { $count ->
        [one] { $count } item was not deleted
       *[other] { $count } items were not deleted
    }
troubles-not-done =
    { $count ->
        [one] { $count } item failed
       *[other] { $count } items failed
    }
troubles-not-deleted-short = { $count } not deleted
troubles-not-done-short = { $count } failed
troubles-deleted-short = { $count } deleted
troubles-done-short = { $count } done
troubles-deleted = Deleted
troubles-done = Done
troubles-none-deleted = Not deleted
troubles-failed = Failed
troubles-more =
    { $count ->
        [one] and { $count } more
       *[other] and { $count } more
    }
troubles-retry = Retry as administrator
stopped-deleting =
    { $count ->
        [0] Canceled. Nothing was deleted.
        [one] Canceled. { $count } item was already deleted.
       *[other] Canceled. { $count } items were already deleted.
    }

drop-move = Move here
drop-copy = Copy here
drop-link = Create link here
drop-nothing = Cancel
drop-picture = Picture
drop-not-kept = This item cannot be saved as a file
nothing-opens-links = No app is installed that opens links

delete-one = Permanently delete { $name }?
delete-many = Permanently delete { $count } items?
delete-about = This cannot be undone.
undo-nothing = Nothing to undo
redo-nothing = Nothing to redo
gone-now = This item no longer exists

leave-title = Files is still working
leave-about = The work can continue in the background. If you stop it, unfinished copies are removed.
leave-going-on = Continue in background
leave-accept = Stop and close
behind-copied = Copied to { $folder }
behind-moved = Moved to { $folder }
behind-unpacked = Extracted to { $folder }
behind-packed = Compressed in { $folder }
behind-deleted =
    { $count ->
        [one] Deleted { $count } item
       *[other] Deleted { $count } items
    }
behind-binned = Moved to trash
behind-put-back = Restored
behind-done = Done
behind-items = { $count ->
    [one] 1 item
   *[other] { $count } items
}
behind-failed = Some items failed
behind-needs-an-answer = Files needs your input
behind-look = Show
behind-of = { $done } of { $whole }
behind-items-of = { $done-count } of { $whole-count ->
    [one] { $whole-count } item
   *[other] { $whole-count } items
}
behind-items-a-second =
    { $count ->
        [one] { $count } item/s
       *[other] { $count } items/s
    }
behind-bytes-a-second = { $size }/s
behind-left-a-moment = Less than a minute left
behind-left-minutes = { $count } min left
behind-left-hours = { $count } h left

unbinned-one = { $name } cannot be moved to the trash
unbinned-many = { $count } items cannot be moved to the trash
unbinned-about = Delete permanently instead? This cannot be undone.

no-bin-one = The existing { $name } cannot be moved to the trash
no-bin-many = { $count } existing items cannot be moved to the trash
no-bin-about = Replace permanently? The old version cannot be restored.

choose-choose = Select
choose-write-over-title = Replace { $name }?
choose-write-over-about = A file with this name already exists. Its contents will be overwritten.
choose-write-over-accept = Replace
choose-name-hint = File name
choose-else-asked = Options
choose-files-count =
    { $count ->
        [one] { $count } file
       *[other] { $count } files
    }

today-at = Today, { $time }
yesterday = Yesterday
yesterday-at = Yesterday, { $time }
date-at = { $date }, { $time }
short-date-at = { $date } { $time }

properties-tab-general = General
properties-tab-permissions = Permissions
properties-tab-details = Details
properties-things = { $count } items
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
properties-of-several-kinds = { $summary }, different types
properties-where = Location
properties-several-places = Different locations
properties-counting = Calculating
properties-still-counting = Still calculating
properties-holds = Contents
properties-holds-summary = { $files }, { $folders }
properties-size-so-far = { $size } so far
properties-opens-with = Opens with
properties-another-program = Other app…
properties-run-on-double-click = Run on double click
properties-run-on-double-click-about = Also when pressing Enter. When off, scripts open as text
run-not-allowed = { $name } was not run. To run it, turn on “Run on double click” in its properties
properties-nothing-yet = Nothing yet
properties-several-people = Different owners
properties-owner-you = { $name } (you)
properties-several-groups = Different groups
properties-something-else = Custom
properties-differs = Mixed
properties-group = Group
properties-in-numbers = Octal
properties-everyone-else = Others
properties-apply-inside = Apply to contents
properties-apply-inside-about = Give all files and folders inside the same permissions
properties-apply-more = Apply…
properties-apply = Apply
properties-apply-title = Apply these permissions to everything inside?
properties-apply-title-about = All files and folders inside will be changed.
properties-advanced = Advanced
properties-run-as-program = Allow running as a program
properties-changed-for-all = Changes apply to all { $count } items.
properties-points-to = Link target
properties-file = File
properties-dimensions = Dimensions
properties-camera = Camera
properties-lens = Lens
properties-exposure = Exposure
properties-taken = Date taken
properties-picture = Image
properties-artist = Artist
properties-album = Album
properties-length = Duration
properties-film = Video
properties-music = Audio
properties-program = App
properties-version = Version
properties-comes-from = Source
properties-from-package = Package { $name }
properties-from-flatpak = Flatpak, from { $remote }
properties-flatpak = Flatpak
properties-appimage = AppImage
properties-snap = Snap
properties-last-opened = Last opened
properties-size-on-drive = Size on disk
properties-free-on-it = Free space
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

search-results = Search results
scope-here = This folder
scope-below = Subfolders
scope-inside = File contents
column-folder = Folder
menu-show-in-folder = Show in folder
command-find-inside = Search file contents
found-count = { $found-count } found
found-looking = Searching… { $found-count } found
found-most = Showing the first { $found-count } results. Type more to narrow the search.
folder-looking = Searching…
folder-none-found-below = No files found here or in subfolders
folder-none-found-inside = No file names or contents match
share-remember = Remember password
share-kept-wrong = The saved password no longer works
share-not-kept = The password was not saved. { $why }

checksum-heading = Checksums
checksum-work-out = Calculate
checksum-working = Calculating
checksum-kinds = MD5, SHA-256 and more

side-open = Split view
side-close = Close split view
side-close-this = Close this side
side-open-here = Open in split view
side-turn = Switch sides
side-copy = Copy to other side
side-move = Move to other side
menu-look-inside = Open archive
menu-unpack-here = Extract here
menu-unpack-to-more = Extract to…
menu-pack-more = Compress…
menu-send-to = Send to { $device }
menu-send-to-away = Send to { $device } (away)
send-to-sent = Sending to { $device }
send-to-waiting = { $device } is away. Files will be sent when it reconnects.
send-to-failed = Could not send to { $device }
unpack-to-title = Extract to which folder?
unpack-to-failed = The folder dialog could not be opened
unpack-done = Extract
unpack-password-of = Password for { $name }
unpack-wrong-password = Wrong password
menu-what-fills-it = Disk usage
menu-hidden-last = Hidden files last
side-hide = Hide from sidebar
side-edit-more = Edit sidebar…
side-is-hidden = Hidden from sidebar
side-show-again = Show
settings-group-side = Sidebar
settings-group-menu = Right-click menu

status-percent = { $percent } %
going-to = To { $folder }
going-copying-to = Copying to { $folder }
going-moving-to = Moving to { $folder }
going-extracting-to = Extracting to { $folder }
going-copied = Copied
going-done = Done
going-items = Items
going-left = Time left
going-left-in = { $time } left
going-seconds = { $count } s
going-minutes = { $count } min
going-hours = { $count } h
going-from = From
going-speed = Speed
going-so-far = { $items } so far
going-more = { $count } more
going-also = Also running
going-waiting = Waiting
