disks = Disks
disks-about = Shows your drives, how they are doing and what is on them.

built-in = Built in
plugged-in = Plugged in
take-out = Take out
open-an-image = Open a disk image…
no-drives = No drives
no-drives-about = A drive you plug in shows up here by itself.
not-reached = Drives could not be reached
not-reached-about = This needs UDisks, a service that does not seem to run.

kind-nvme = NVMe solid-state drive
kind-solid = Solid-state drive
kind-spinning = Hard disk
kind-stick = USB stick
kind-card = Memory card
kind-disc = Disc
kind-image = Disk image
kind-together = Several drives as one

healthy = Healthy
worth-watching = Worth watching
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
starting = Startup
whole-drive = Whole drive
part-number = Partition { $number }
locked = Locked
holds-nothing = Nothing on it yet
format-encrypted = { $format }, encrypted
no-table = Not partitioned
parts-counted =
    { $count ->
        [one] { $count } partition
       *[other] { $count } partitions
    }
unused-space = Unused space
unused = { $size } unused
all-is-used = No unused space

copy-the-serial = Copy serial number
is-copied = Serial number copied
erase-for-gpt = Erase drive (GPT, for today’s computers)…
erase-for-mbr = Erase drive (MBR, for old computers)…
more = More
unlock = Unlock
lock-it = Lock
open-in-files = Open in Files
unmount = Unmount
format-ellipsis = Format…
resize-ellipsis = Resize…
rename-ellipsis = Rename…
change-passphrase-ellipsis = Change passphrase…
check-the-files = Look for damage
mend-the-files = Repair
save-part-image = Save as image…
remove-part = Delete partition…
new-part = New partition
new-part-ellipsis = New partition…

space-used = Space used
format = Format
mounted-at = Mounted at
not-mounted = Not mounted
device = Device
size = Size
begins-at-start = Mount when the computer starts

drive-health = Drive health
view-numbers = View numbers
life-left = { $share }% life left
speed = Speed
measure = Measure
not-measured = Not measured yet
reading = Reading
drive-images = Drive images
images-about = Back up this drive, or write an ISO that starts a computer
images-not-of-the-machine = Not for the drive this computer runs from
save-an-image = Save image…
write-an-image = Write image…
choose-what-to-write = Choose an image to write
images = Disk images
every-file = All files

back = Back
look-again = Check now
no-health = This drive does not say how it is doing
no-health-about = Sticks and cards mostly cannot
is-healthy = This drive is healthy
is-healthy-about = It reports nothing you need to worry about.
is-worn = This drive has used up the life it was rated for
is-worn-about = It may well go on for years, but keep a backup of what matters.
is-worth-watching = This drive had trouble
is-worth-watching-about = It still works. Keep a backup and look here now and then.
is-failing = This drive is failing
is-failing-about = Copy what matters somewhere else now, then replace it.
test-it = Run self-test
test-goes-on = Self-test running, { $share }% done
test-passed = Last self-test found nothing
test-failed = Last self-test found faults
test-broken = Last self-test did not finish
warmth = Temperature
life-used = Life used
spare = Spare left
was-written = Written so far
was-read = Read so far
has-run = Has run for
was-begun = Times started
was-cut-off = Times cut off from power
errors = Errors reading or writing
bad-sectors = Damaged spots
all-readings = Everything the drive reports
reads-at = Reads at
answers-after = Answers after
measure-speed = Measure speed
measure-about = This only reads, so nothing on the drive changes.
begin-of-the-drive = Start of the drive
end-of-the-drive = End of the drive

format-the = Format “{ $name }”
erase-and-format = Erase and format “{ $name }”?
format-it = Format
erase-and-format-it = Erase and format
make-it = Create
bytes-are-lost = { $size } will be erased
everything-is-lost = Everything on it will be erased
is-lost-about = What is on “{ $name }” is gone for good. This cannot be undone.
type-to-allow = Type { $name } to allow it
new-name = Name
no-name = No name
encrypt = Encrypt with a passphrase
encrypt-about = Only Linux opens it then
passphrase = Passphrase
passphrase-again = The same again
passphrase-now = Passphrase now
passphrase-new = New passphrase
passphrase-cannot-be-found = If you forget it, nobody can bring back what is on it.
overwrite = Overwrite old data
overwrite-about = Takes long, so that nobody can bring it back
for-linux = For Linux
for-linux-with-snapshots = For Linux, with snapshots
for-large-files = For Linux and very large files
for-flash = For Linux, on sticks and cards
for-everything-small = For everything, files up to 4 GB
for-everything = For Linux, Windows and Mac
for-windows = For Windows

remove-the = Delete “{ $name }”?
remove-about = Its { $size } become unused space.
remove-it = Delete partition
erase-the = Erase “{ $name }”?
erase-about = All partitions go. After that you can make new ones.
erase-it = Erase drive
write-onto = Write an image to “{ $name }”?
write-about = “{ $file }” takes over the whole drive. Afterwards it is read again to make sure all of it arrived.
write-disc-about = “{ $file }” is a Windows disc. Its files are put on the drive so that computers with UEFI start from it.
write-it = Erase and write
resize-the = Resize “{ $name }”
resize-about = Files stay. Do not cut the power while it runs, and keep a backup.
resize-it = Resize
at-least = At least { $size }
at-most = At most { $size }
rename-the = Rename “{ $name }”
unlock-the = Unlock “{ $name }”
change-passphrase-of = Change the passphrase of “{ $name }”
change-it = Change

doing-saves = Saving an image of “{ $name }”
doing-writes = Writing “{ $file }” to “{ $drive }”
doing-measures = Measuring the speed of “{ $name }”
doing-formats = Formatting “{ $name }”
doing-makes = Making a partition on “{ $name }”
doing-erases = Erasing “{ $name }”
doing-removes = Deleting “{ $name }”
doing-resizes = Resizing “{ $name }”
doing-checks = Looking for damage on “{ $name }”
doing-mends = Repairing “{ $name }”
doing-closes = Closing “{ $name }”
doing-takes-out = Taking out “{ $name }”
doing-opens = Opening “{ $name }”
doing-changes = Changing the drive
did-not-work = Did not work: { $what }
image-is-saved = “{ $name }” is saved
image-has-gaps = { $size } could not be read and were left empty
image-has-gaps-and-the-earlier-stays = { $size } could not be read and were left empty. “{ $file }” from before is still there
image-is-written = “{ $name }” is ready
image-is-checked = All of it arrived. You can start a computer from it now
is-mended = “{ $name }” is in order again
is-not-mended = “{ $name }” could not be repaired
is-not-mended-about = Copy what can still be read, then format it
is-sound = No damage on “{ $name }”
is-damaged = “{ $name }” is damaged
is-damaged-about = Its files are out of order. “Repair” may put them right
is-formatted = “{ $name }” is formatted
is-erased = “{ $name }” is empty
is-resized = “{ $name }” has its new size
can-be-taken-out = { $name } can be taken out now
left-a-moment = Under a minute left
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

error-of-the-machine = This computer runs from it
error-locked = It is locked. Unlock it first
error-does-not-fit = There is not enough room for that
error-gives-nothing = The drive gives nothing any more. It may be broken or unplugged
error-not-open = It is not mounted
error-busy = Something on it is still in use
error-not-allowed = You may not do that
error-stopped = It was stopped
error-wrong-passphrase = That passphrase is wrong
error-not-reached = Drives could not be reached
error-too-large = “{ $file }” does not fit on { $drive }
error-starts-nothing = No computer starts from “{ $file }”
error-cannot-be-split = “{ $file }” holds a file too large for a stick that starts a computer
error-gone = The drive is gone
error-differs = What was read back is not what was written. The drive may be broken
error-image = The image could not be read: { $why }
error-read = { $path } could not be read: { $why }
error-write = { $path } could not be written: { $why }
