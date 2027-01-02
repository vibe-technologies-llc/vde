app-name = Archives
app-about = Open, extract and create archives

unpack-all = Extract all
unpack-chosen =
    { $count ->
        [one] Extract { $count } item
       *[other] Extract { $count } items
    }
extract-to-folder = Extract to { $folder }
extract-to = Extract to
only-new = New
others =
    { $count ->
        [one] { $count } more item
       *[other] { $count } more items
    }
this-computer = This computer
free = { $size } free
other-folder = Other folder…
share-done = { $percent } %
fact-extracted = Extracted
fact-done = Done
fact-speed = Speed
fact-time-left = Time left
each-second = { $size }/s
time-seconds = { $count } s
time-minutes = { $count } min
time-hours = { $count } h
time-left = { $time } left
to = To
to-folder = To { $folder }
do-move = Move
show-in-files = Show in Files
open-archive = Open archive
recent = Recent
recent-about = { $folder } · { $day }

facts-reading =
    { $count ->
        [one] Reading · { $count } file so far
       *[other] Reading · { $count } files so far
    }
no-date = No date
folders = Folders
empty-archive = This archive is empty
empty-folder = { $name } is empty
failed-title = This archive could not be opened
move-afterwards = Move archive to trash afterward
move-archive-to-bin = Move archive to trash
move-to-bin = Move to trash

locked-title = Password required
locked-about = To open or extract files
locked-names-hidden = File names are encrypted
locked-names-hidden-about = Enter the password to see what is inside.
unlock = Unlock
password-placeholder = Password
password-wrong = Wrong password

packing-title = Compressing { $name }
unpacking-title = Extracting { $name }
unpacking-to = Extracting to { $folder }
unpacked-to = Extracted to { $folder }
testing-title = Testing { $name }
editing-title = Updating { $name }
progress-of = { $done } of { $whole }
unpacked-summary =
    { $count ->
        [one] { $name } · { $count } file
       *[other] { $name } · { $count } files
    }
packed-title = Archive created
packed-summary = { $name } in { $folder } · { $size }

damaged-title = This archive is damaged
damaged-about = The end is missing. The download may be incomplete. Try downloading it again.
unsafe-title = This archive is not safe to extract
unsafe-about = It contains files that would be written outside the folder. Nothing was extracted.
no-room-title = Not enough space
no-room-about = { $needed } needed, { $free } free.
rar-title = RAR archives are not supported yet
rar-about = Use another app to extract this archive.
not-archive-title = This file is not an archive
not-archive-about = Its format is not supported.
unknown-method-title = Unsupported compression
unknown-method-about = This archive uses a compression method that is not supported.
tested-title = No errors found
tested-about =
    { $count ->
        [one] { $count } file was checked
       *[other] { $count } files were checked
    }

nothing-open-title = No archive open
nothing-open-about = Drop an archive here to open it, or files to compress them.

new-archive = New archive
compress = Compress
new-archive-empty = No files added
new-archive-empty-about = Drag files here, or add them with the button above.
new-archive-more = Drag more files here to add them
remove = Remove
kind-label = Format

search-placeholder = Search archive
column-name = Name
column-size = Size
column-packed = Compressed
column-changed = Modified
column-folder = Folder
today-at = Today, { $time }
yesterday-at = Yesterday, { $time }
date-at = { $date }, { $time }
files-selected = { $count } selected
selected-of = { $count } of { $whole } selected
chosen-items =
    { $count ->
        [one] { $count } selected item
       *[other] { $count } selected items
    }
search-empty-title = No results
search-empty-about = Try a different name.

menu-add-files = Add files…
menu-open-archive = Open archive…
menu-properties = Properties
more = More
tool-add-files = Add files
go-back = Back
go-forward = Forward
go-up = Up
new-tab = New tab
close-tab = Close tab
next-tab = Next tab
previous-tab = Previous tab
menu-new-folder = New folder…
menu-test = Check for errors
menu-show-in-folder = Show in folder
menu-preview = Preview
menu-unpack-here = Extract here
menu-unpack-to = Extract to…
menu-delete = Delete from archive
off-locked = Enter the password first
off-working = Wait until the current task is done
off-parts = Archives in parts cannot be changed
off-kind = { $kind } archives cannot be changed

dialog-new-folder = New folder
dialog-create = Create
dialog-keep-going = Continue
dialog-stop-and-close = Stop and close
dialog-close-title = Still working
dialog-close-about = The work can continue in the background after you close this window.

preview-unavailable = No preview available.
fact-kind = Type
fact-items = Selected
fact-contents = Contents
fact-location = Location
fact-encrypted = Encrypted
fact-files =
    { $count ->
        [one] { $count } file
       *[other] { $count } files
    }
yes = Yes
no = No

settings-group = Archive
settings-new-folder = Extract into a new folder
settings-new-folder-about = Named after the archive
settings-bin-about = Move the archive to the trash after extracting

choose-archive-title = Open archive
choose-folder-title = Choose a folder
choose-files-title = Add files to archive
filter-archives = Archives

status-binned = Moved to trash
status-copied = Copied
status-undone = Archive restored
status-added = Added to archive
status-removed = Deleted from archive
status-renamed = Renamed
status-no-name = This name cannot be used
status-folder-made = Folder created
status-open-failed = Could not open { $name }
status-name-taken = { $name } already exists in this archive
status-program-not-opened = Programs cannot be run from inside an archive: { $name }
status-edit-failed = The archive could not be changed
status-bin-failed = The archive could not be moved to the trash
status-undo-failed = The archive could not be restored
left-out =
    { $count ->
        [one] { $count } item was skipped, such as a link that points outside
       *[other] { $count } items were skipped, such as links that point outside
    }
