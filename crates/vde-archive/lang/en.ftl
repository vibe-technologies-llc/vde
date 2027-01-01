app-name = Archive
app-about = Open, extract and create archives

unpack = Extract
unpack-all = Extract all
unpack-chosen =
    { $count ->
        [one] Extract { $count } file
       *[other] Extract { $count } files
    }
look-inside = Browse files
change = Change
to = To
show-in-files = Show in Files
pack = Compress
open-archive = Open archive
back-to-card = Back

facts-packed-unpacked =
    { $count ->
        [one] { $count } file · { $packed } compressed · { $unpacked } extracted
       *[other] { $count } files · { $packed } compressed · { $unpacked } extracted
    }
facts-saved =
    { $count ->
        [one] { $count } file · { $packed } compressed · { $unpacked } extracted · { $share } % saved
       *[other] { $count } files · { $packed } compressed · { $unpacked } extracted · { $share } % saved
    }
facts-unpacked =
    { $count ->
        [one] { $count } file · { $unpacked } extracted
       *[other] { $count } files · { $unpacked } extracted
    }
facts-reading =
    { $count ->
        [one] Reading · { $count } file so far
       *[other] Reading · { $count } files so far
    }
facts-locked = Encrypted { $kind } archive · { $size }
facts-kind = { $kind } archive · { $size }

one-folder = 1 folder: { $name }
one-file = 1 file: { $name }
many-files-one-folder =
    { $count ->
        [one] { $count } file, extracted to a new folder
       *[other] { $count } files, extracted to a new folder
    }
empty-archive = This archive is empty

kind-photos =
    { $count ->
        [one] { $count } photo
       *[other] { $count } photos
    }
kind-films =
    { $count ->
        [one] { $count } video
       *[other] { $count } videos
    }
kind-music =
    { $count ->
        [one] { $count } audio file
       *[other] { $count } audio files
    }
kind-documents =
    { $count ->
        [one] { $count } document
       *[other] { $count } documents
    }
kind-other =
    { $count ->
        [one] { $count } other file
       *[other] { $count } other files
    }

new-folder-in = New folder in { $folder } · { $free } free
into-folder = Into { $folder } · { $free } free
move-afterwards = Move archive to trash afterward
move-archive-to-bin = Move archive to trash
move-to-bin = Move to trash

warn-loose-title =
    { $count ->
        [one] { $count } file without a folder
       *[other] { $count } files without a folder
    }
warn-loose-about = They will be extracted to a new folder
warn-grows-title = { $times } times larger when extracted
warn-grows-about = { $packed } becomes { $unpacked }. { $free } free
warn-programs-title =
    { $count ->
        [one] Contains { $count } program
       *[other] Contains { $count } programs
    }
warn-programs-about = { $names }. They are not run when you extract them
program-chip = Program

locked-title = Password required
locked-names-hidden = File names are encrypted too
locked-files-only = The files in this archive are encrypted
password-placeholder = Password
password-wrong = Wrong password.

unpacking-title = Extracting { $name }
packing-title = Compressing { $name }
testing-title = Testing { $name }
editing-title = Updating { $name }
progress-of = { $done } of { $whole }
progress-of-left = { $done } of { $whole } · { $left }
left-seconds =
    { $count ->
        [one] about { $count } second left
       *[other] about { $count } seconds left
    }
left-minutes =
    { $count ->
        [one] about { $count } minute left
       *[other] about { $count } minutes left
    }
left-moment = almost done

unpacked-title = Extracted
unpacked-undo = Extracted · Undo
unpacked-summary =
    { $count ->
        [one] { $name } in { $folder } · { $count } file
       *[other] { $name } in { $folder } · { $count } files
    }
packed-title = Archive created
packed-summary = { $name } in { $folder } · { $size }
drag-where-you-want = Drag it to where you need it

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
new-sources-one =
    { $count ->
        [one] { $first } · { $count } file · { $size }
       *[other] { $first } · { $count } files · { $size }
    }
new-sources-many =
    { $count ->
        [one] { $first } and { $more-count } more · { $count } file · { $size }
       *[other] { $first } and { $more-count } more · { $count } files · { $size }
    }
kind-label = Format
kind-zip-about = Works on every computer.
kind-seven-about = Smaller than ZIP, but not supported everywhere.
kind-tar-gz-about = Common on Linux. Keeps permissions and links.
kind-tar-xz-about = Smallest, but slow to create.
squeeze-label = Compression
squeeze-fast = Fast
squeeze-normal = Normal
squeeze-small = Maximum
squeeze-media-hint = Photos and videos barely get smaller.
save-in = Save to
password-label = Password

search-placeholder = Search archive
column-name = Name
column-size = Size
chosen-summary =
    { $count ->
        [one] { $count } selected · { $size }
       *[other] { $count } selected · { $size }
    }
drag-hint = Drag files out to extract them
search-empty-title = No results
search-empty-about = Try a different name.

menu-add-files = Add files…
menu-new-folder = New folder…
menu-test = Check for errors
menu-new-archive = New archive…
menu-show-in-folder = Show in folder
menu-open = Open
menu-preview = Preview
menu-unpack-here = Extract here
menu-unpack-to = Extract to…
menu-copy-path = Copy path
menu-rename = Rename
menu-delete = Delete from archive

dialog-new-folder = New folder
dialog-rename = Rename
dialog-create = Create
dialog-keep-going = Continue
dialog-stop-and-close = Stop and close
dialog-close-title = Still working
dialog-close-about = The work can continue in the background after you close this window.

preview-loading = Loading preview…
preview-unavailable = No preview available.
preview-open = Open

settings-group = Archive
settings-open-how = When opening an archive
settings-open-how-about = What to show first
settings-ask = Extract options
settings-inside = File list
settings-bin-about = Move the archive to the trash after extracting

choose-archive-title = Open archive
choose-folder-title = Choose a folder
choose-files-title = Add files to archive
filter-archives = Archives

status-copied-path = Path copied
status-binned = Moved to trash
status-undone = Archive restored
status-added = Added to archive
status-removed = Deleted from archive
status-renamed = Renamed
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
