disks = Disks
disks-about = Manage drives and partitions, and check their health.

built-in = Internal
plugged-in = Removable
take-out = Eject
open-an-image = Open disk image…
no-drives = No drives
no-drives-about = Connected drives appear here.
not-reached = Drives are not available
not-reached-about = The UDisks service is not running.

kind-nvme = NVMe SSD
kind-solid = SSD
kind-spinning = Hard disk
kind-stick = USB stick
kind-card = Memory card
kind-disc = Disc
kind-image = Disk image
kind-together = Combined drives

healthy = Healthy
worth-watching = Warning
failing = Failing
degrees = { $degrees } °C
a-second = { $amount }/s
percent = { $share }%
milliseconds = { $time } ms
hours = { $time } h
gigabytes = GB
done-of = { $done } of { $whole }

swap = Swap
more-parts = More partitions
system = System
starting = Boot
whole-drive = Whole drive
part-number = Partition { $number }
locked = Locked
holds-nothing = Empty
format-encrypted = { $format }, encrypted
no-table = Not partitioned
parts-counted =
    { $count ->
        [one] { $count } partition
       *[other] { $count } partitions
    }
unused-space = Unallocated space
unused = { $size } unallocated
all-is-used = No unallocated space

copy-the-serial = Copy serial number
is-copied = Serial number copied
erase-for-gpt = Erase drive (GPT, recommended)…
erase-for-mbr = Erase drive (MBR, for older computers)…
erase-itself-ellipsis = Secure erase…
more = More
unlock = Unlock
lock-it = Lock
open-in-files = Open in Files
unmount = Unmount
format-ellipsis = Format…
resize-ellipsis = Resize…
move-ellipsis = Move…
rename-ellipsis = Rename…
change-passphrase-ellipsis = Change passphrase…
check-the-files = Check for errors
mend-the-files = Repair
save-part-image = Save as image…
remove-part = Delete partition…
new-part = New partition
new-part-ellipsis = New partition…

space-used = Used space
format = File system
mounted-at = Mounted at
not-mounted = Not mounted
device = Device
size = Size
begins-at-start = Mount at startup

drive-health = Drive health
view-numbers = View numbers
life-left = { $share }% life remaining
speed = Speed
measure = Test
not-measured = Not tested yet
reading = Reading
writing = Writing
drive-images = Drive images
images-about = Back up this drive or create a bootable USB stick
images-not-of-the-machine = Not available for the system drive
save-an-image = Save image…
write-an-image = Write image…
choose-what-to-write = Choose a disk image
images = Disk images
every-file = All files

back = Back
look-again = Refresh
no-health = No health information
no-health-about = Most USB sticks and memory cards do not report it
is-healthy = This drive is healthy
is-healthy-about = No problems were reported.
is-worn = This drive has reached its rated lifetime
is-worn-about = It may still work for years, but back up important files.
is-worth-watching = This drive has had errors
is-worth-watching-about = It still works. Back up your files and check it regularly.
is-failing = This drive is failing
is-failing-about = Back up your files now and replace the drive.
self-test = Self-test
tests-about = The extended test reads the whole drive and can take hours. You can keep using the drive.
test-shortly = Run short test
test-thoroughly = Run extended test
test-goes-on = Self-test running, { $share }% complete
test-passed = Last self-test: no errors
test-failed = Last self-test: errors found
test-broken = Last self-test was not completed
warmth = Temperature
life-used = Lifetime used
spare = Spare blocks left
was-written = Total written
was-read = Total read
has-run = Power-on time
was-begun = Power cycles
was-cut-off = Unsafe shutdowns
errors = Read and write errors
bad-sectors = Bad sectors
change-over-days =
    { $count ->
        [one] Change in { $count } day
       *[other] Change in { $count } days
    }
change-over-months =
    { $count ->
        [one] Change in { $count } month
       *[other] Change in { $count } months
    }
grew-by = +{ $amount }
has-not-changed = No change
told-is-failing = “{ $name }” is failing
told-has-errors = “{ $name }” has new errors
told-has-errors-about = It still works. Back up your files and run an extended self-test.
told-is-worn = “{ $name }” has reached its rated lifetime
show-the-drive = Show
all-readings = All values
reads-at = Read speed
writes-at = Write speed
answers-after = Access time
measure-speed = Test speed
measure-about = Reads from the drive, then writes a temporary file of up to 1 GB. Your files are not changed.
measure-unmounted = Only reading is tested. Mount a partition to test writing too.
begin-of-the-drive = Start of the drive
end-of-the-drive = End of the drive

format-the = Format “{ $name }”
erase-and-format = Erase and format “{ $name }”?
format-it = Format
erase-and-format-it = Erase and format
make-it = Create
bytes-are-lost = { $size } will be erased
everything-is-lost = Everything on it will be erased
is-lost-about = All data on “{ $name }” will be permanently deleted. This cannot be undone.
type-to-allow = Type { $name } to confirm
new-name = Name
no-name = No name
encrypt = Encrypt
encrypt-about = Protected by a passphrase. Only readable on Linux
passphrase = Passphrase
passphrase-again = Confirm passphrase
passphrase-now = Current passphrase
passphrase-new = New passphrase
passphrase-cannot-be-found = If you forget the passphrase, your data cannot be recovered.
overwrite = Overwrite existing data
overwrite-about = Takes longer, but old files cannot be recovered
for-linux = Recommended for Linux
for-linux-with-snapshots = For Linux, with snapshots
for-large-files = For Linux and very large files
for-flash = For Linux, for USB sticks and memory cards
for-everything-small = Works everywhere, files up to 4 GB
for-everything = For Linux, Windows and macOS
for-windows = For Windows

remove-the = Delete “{ $name }”?
remove-about = { $size } will become unallocated.
remove-it = Delete partition
erase-the = Erase “{ $name }”?
erase-about = All partitions will be deleted.
erase-it = Erase drive
erase-itself-the = Secure erase “{ $name }”?
erase-itself-about = The drive erases itself with its own command, including areas that other programs cannot reach.
way-to-erase = Method
way-ata = Secure erase
way-ata-about = Erases all user data
way-ata-enhanced = Enhanced secure erase
way-ata-enhanced-about = Also erases blocks that are no longer in use
way-format = Format
way-format-about = Erases all user data
way-sanitize = Sanitize
way-sanitize-about = Also erases caches and spare blocks. Cannot be stopped
takes-a-moment = Takes about a minute.
takes-minutes =
    { $count ->
        [one] Takes about { $count } minute.
       *[other] Takes about { $count } minutes.
    }
takes-hours =
    { $count ->
        [one] Takes about { $count } hour.
       *[other] Takes about { $count } hours.
    }
takes-some-minutes = Usually takes a few minutes.
takes-up-to-hours = Takes a few minutes to several hours, depending on the drive.
power-cut-ata = If the power fails, the drive can stay locked and may only work again with the manufacturer’s tool.
power-cut-format = If the power fails, the drive cannot be used until you erase it again.
power-cut-sanitize = If the power fails, the drive continues when it is turned on again. It cannot be used until it is done.
is-frozen = The drive is frozen
is-frozen-about = The firmware of this computer blocks secure erase. Put the computer to sleep, wake it and try again.
write-onto = Write an image to “{ $name }”?
write-about = “{ $file }” will replace everything on the drive. It is verified after writing.
write-disc-about = “{ $file }” is a Windows installer. The stick will boot on computers with UEFI.
write-it = Erase and write
move-the = Move “{ $name }”
space-before = Free space before
move-it = Move
move-about = A system installed on this drive may not start until its boot loader is repaired.
move-backup = Make a backup first
power-cut-move = If the power fails, the files cannot be read until you continue the move here, on this computer. It cannot be stopped.
power-cut-move-whole = If the power fails, the partition stays where it was and nothing is lost.
move-was-cut-off = Moving “{ $name }” was interrupted
move-was-cut-off-about = Its files cannot be read until the move is finished. Do not change this drive before.
move-goes-on = Continue
resize-the = Resize “{ $name }”
resize-about = Your files are kept. Make a backup first and do not turn off the computer.
resize-it = Resize
at-least = Minimum: { $size }
at-most = Maximum: { $size }
rename-the = Rename “{ $name }”
unlock-the = Unlock “{ $name }”
change-passphrase-of = Change the passphrase of “{ $name }”
change-it = Change

doing-saves = Saving an image of “{ $name }”
doing-writes = Writing “{ $file }” to “{ $drive }”
doing-measures = Testing the speed of “{ $name }”
doing-formats = Formatting “{ $name }”
doing-makes = Creating partition on “{ $name }”
doing-erases = Erasing “{ $name }”
doing-removes = Deleting “{ $name }”
doing-moves = Moving “{ $name }”
doing-resizes = Resizing “{ $name }”
doing-checks = Checking “{ $name }” for errors
doing-mends = Repairing “{ $name }”
doing-closes = Locking “{ $name }”
doing-takes-out = Ejecting “{ $name }”
doing-opens = Unlocking “{ $name }”
doing-changes = Applying changes
did-not-work = Failed: { $what }
image-is-saved = “{ $name }” saved
image-has-gaps = { $size } could not be read and were left empty
image-has-gaps-and-the-earlier-stays = { $size } could not be read and were left empty. The earlier file “{ $file }” was kept
image-is-written = “{ $name }” is ready
image-is-checked = Verified. You can boot a computer from it now
is-mended = “{ $name }” was repaired
is-not-mended = “{ $name }” could not be repaired
is-not-mended-about = Copy the files you can still read, then format it
is-sound = No errors found on “{ $name }”
is-damaged = Errors found on “{ $name }”
is-damaged-about = Use “Repair” to try to fix them
is-formatted = “{ $name }” formatted
is-erased = “{ $name }” erased
is-moved = “{ $name }” moved
is-resized = “{ $name }” resized
can-be-taken-out = { $name } can be removed safely
left-a-moment = Less than a minute left
left-minutes =
    { $count ->
        [one] { $count } minute left
       *[other] { $count } minutes left
    }
left-hours =
    { $count ->
        [one] { $count } hour left
       *[other] { $count } hours left
    }

error-of-the-machine = The system is running from this drive
error-locked = It is locked. Unlock it first
error-does-not-fit = Not enough space
error-gives-nothing = The drive is not responding. It may be broken or unplugged
error-table-not-understood = The partition table is damaged or unknown
error-new-place-not-known = The partition was moved, but the system still uses its old place. Restart the computer before you use this drive, or changes will be lost
error-not-noted = The progress could not be saved. Free up space in your home folder and continue
error-shares-its-drive = Other drives in this list are part of the same device
error-not-erased = The drive reported that it could not be erased
error-not-open = It is not mounted
error-busy = The drive is still in use
error-not-allowed = Permission denied
error-stopped = Canceled
error-wrong-passphrase = Wrong passphrase
error-not-reached = Drives are not available
error-too-large = “{ $file }” does not fit on { $drive }
error-starts-nothing = “{ $file }” is not bootable
error-cannot-be-split = “{ $file }” contains a file that is too large for a bootable stick
error-gone = The drive was removed
error-differs = Verification failed. The drive may be broken
error-image = The image could not be read: { $why }
error-read = { $path } could not be read: { $why }
error-write = { $path } could not be written: { $why }
