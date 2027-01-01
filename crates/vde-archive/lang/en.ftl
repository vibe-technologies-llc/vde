app-name = Archive
app-about = Opens, unpacks and makes archives

unpack = Unpack
unpack-all = Unpack all
unpack-chosen =
    { $count ->
        [one] Unpack { $count } file
       *[other] Unpack { $count } files
    }
look-inside = Look inside
change = Change
to = To
show-in-files = Show in Files
pack = Pack
open-archive = Open an archive
back-to-card = Back to card

facts-packed-unpacked =
    { $count ->
        [one] { $count } file · { $packed } packed · { $unpacked } unpacked
       *[other] { $count } files · { $packed } packed · { $unpacked } unpacked
    }
facts-saved =
    { $count ->
        [one] { $count } file · { $packed } packed · { $unpacked } unpacked · { $share } % saved
       *[other] { $count } files · { $packed } packed · { $unpacked } unpacked · { $share } % saved
    }
facts-unpacked =
    { $count ->
        [one] { $count } file · { $unpacked } unpacked
       *[other] { $count } files · { $unpacked } unpacked
    }
facts-reading =
    { $count ->
        [one] Reading · { $count } file so far
       *[other] Reading · { $count } files so far
    }
facts-locked = Locked { $kind } archive · { $size }
facts-kind = { $kind } archive · { $size }

one-folder = One folder, { $name }
one-file = One file, { $name }
many-files-one-folder =
    { $count ->
        [one] { $count } file, put in one new folder
       *[other] { $count } files, put in one new folder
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
move-afterwards = Move the archive to the trash afterward
move-archive-to-bin = Move archive to the trash
move-to-bin = Move to the trash

warn-loose-title =
    { $count ->
        [one] { $count } loose file
       *[other] { $count } loose files
    }
warn-loose-about = They stay together in one new folder
warn-grows-title = Grows { $times } times
warn-grows-about = { $unpacked } from { $packed }, and { $free } are free
warn-programs-title =
    { $count ->
        [one] { $count } program inside
       *[other] { $count } programs inside
    }
warn-programs-about = { $names }. Unpacking does not start them
program-chip = Program

locked-title = Locked with a password
locked-names-hidden = Its names are hidden until it is opened
locked-files-only = Its files open with the password
password-placeholder = Password
password-wrong = That password is wrong.

unpacking-title = Unpacking { $name }
packing-title = Packing { $name }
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
left-moment = a moment left

unpacked-title = Unpacked
unpacked-undo = Unpacked · Undo
unpacked-summary =
    { $count ->
        [one] { $name } in { $folder } · { $count } file
       *[other] { $name } in { $folder } · { $count } files
    }
packed-title = Packed
packed-summary = { $name } in { $folder } · { $size }
drag-where-you-want = Drag it where you want it

damaged-title = This archive is damaged
damaged-about = Its end is missing, as when a download stops halfway. Get it again.
unsafe-title = This archive will not be unpacked
unsafe-about = One of its names leads outside the folder. Nothing was written.
no-room-title = There is not enough room
no-room-about = There is not enough room. { $needed } are needed and { $free } are free.
rar-title = RAR archives cannot be opened yet.
rar-about = Another program is needed to unpack RAR archives.
not-archive-title = This file is not an archive
not-archive-about = Its contents do not match any archive format VDE reads.
unknown-method-title = This archive uses an unknown method
unknown-method-about = VDE cannot read the way its files were packed.

tested-title = Nothing is damaged
tested-about =
    { $count ->
        [one] All { $count } file was read to the end
       *[other] All { $count } files were read to the end
    }

nothing-open-title = No archive is open
nothing-open-about = Drop one here to look inside, or files to pack them.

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
kind-label = Kind
kind-zip-about = Opens on every computer.
kind-seven-about = Smaller than ZIP. Not every computer opens it.
kind-tar-gz-about = Usual on Linux. Keeps permissions and links.
kind-tar-xz-about = Smallest of these, and slow to make.
squeeze-label = Squeeze
squeeze-fast = Fast
squeeze-normal = Normal
squeeze-small = Small
squeeze-media-hint = Photos and videos hardly get smaller.
save-in = Save in
password-label = Password

search-placeholder = Search in this archive
column-name = Name
column-size = Size
chosen-summary =
    { $count ->
        [one] { $count } chosen · { $size }
       *[other] { $count } chosen · { $size }
    }
drag-hint = Drag a file out to take only that one
search-empty-title = Nothing matches
search-empty-about = Try another part of a name.

menu-add-files = Add files…
menu-new-folder = New folder…
menu-test = Test for damage
menu-new-archive = New archive…
menu-show-in-folder = Show in folder
menu-open = Open
menu-preview = Preview
menu-unpack-here = Unpack here
menu-unpack-to = Unpack to…
menu-copy-path = Copy path
menu-rename = Rename…
menu-delete = Delete from the archive

dialog-new-folder = New folder
dialog-rename = Rename
dialog-create = Create
dialog-keep-going = Keep going
dialog-stop-and-close = Stop and close
dialog-close-title = Work is still going on
dialog-close-about = Closing this window leaves the work to the panel.

preview-loading = Reading preview…
preview-unavailable = No preview for this file.
preview-open = Open

settings-group = Archive
settings-open-how = Open archives
settings-open-how-about = Choose whether an archive asks to unpack or opens inside first
settings-ask = Ask to unpack
settings-inside = Look inside
settings-bin-about = Put the archive in the trash once unpacking finishes

choose-archive-title = Open an archive
choose-folder-title = Choose a folder
choose-files-title = Add files to the archive
filter-archives = Archives

status-copied-path = Path copied
status-binned = Moved to the trash
status-undone = Archive restored
status-added = Added to the archive
status-removed = Removed from the archive
status-renamed = Renamed inside the archive
status-folder-made = Folder added
status-open-failed = Could not open { $name }
status-name-taken = There is already something called { $name } in the archive
status-program-not-opened = Programs are not started from inside an archive: { $name }
status-edit-failed = Could not change the archive
status-bin-failed = Could not move the archive to the trash
status-undo-failed = Could not restore the archive
left-out =
    { $count ->
        [one] { $count } thing was left out, such as a link that leads outside
       *[other] { $count } things were left out, such as links that lead outside
    }
