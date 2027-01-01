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
more = More
unlock = Unlock
lock-it = Lock
open-in-files = Open in Files
unmount = Unmount
format-ellipsis = Format…
resize-ellipsis = Resize…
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
answers-after = Access time
measure-speed = Test speed
measure-about = This is a read-only test. Your data is not changed.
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
write-onto = Write an image to “{ $name }”?
write-about = “{ $file }” will replace everything on the drive. It is verified after writing.
write-disc-about = “{ $file }” is a Windows installer. The stick will boot on computers with UEFI.
write-it = Erase and write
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
