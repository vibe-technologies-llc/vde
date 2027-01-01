compress = Compress
compress-one = Compress { $name }
compress-many =
    { $count ->
        [one] Compress { $count } item
       *[other] Compress { $count } items
    }
default-name = Archive
counting = Counting files…
files-and-size =
    { $count ->
        [one] { $count } file · { $size }
       *[other] { $count } files · { $size }
    }
part-archive = Archive
part-password = Password
part-files = Files
format = Format
format-zip = Opens on every computer
format-seven-zip = Smaller than ZIP, but some computers need an app to open it
format-tar-zstd = Small and very fast to create. Made for Linux
format-tar-xz = Smallest, but slow to create. Made for Linux
format-tar-gzip = Opens on every Linux computer and Mac
format-tar = Keeps the files together without making them smaller
compression = Compression
compression-none = None, as tar does not compress
compression-only-one = tar.zst has one level
fast = Fast
normal = Normal
small = Small
save-to = Save to
other-folder = Other folder…
choose-folder = Save the archive to which folder?
password = Password
password-again = Repeat password
password-forgotten = A forgotten password cannot be recovered.
passwords-differ = The passwords do not match
password-not-repeated = Repeat the password to continue
hide-names = Hide file names
hide-names-about = Nobody sees what is inside without the password
hide-names-not = { $format } archives always show their file names
no-password-title = { $format } archives cannot have a password
no-password-about = Choose a format that can.
use-format = Use { $format }
skip-hidden = Skip hidden files
skip-hidden-none = There are none
skip-hidden-about =
    { $count ->
        [one] { $count } file, { $name }
       *[other] { $count } files, such as { $name }
    }
skip-named = Skip files named
skip-add = Add
skip-hint = For example *.tmp
skip-remove = Stop skipping { $name }
split = Split into parts
split-about = For small drives and email
split-no = Off
split-email = { $size } (email)
split-cd = { $size } (CD)
split-fat = { $size } (FAT32)
move-originals = Move originals to trash
move-originals-about = Once the archive is complete
with-password = { $format } · password
without-password = { $format } · no password
nothing-left = No files to compress
name-needed = Enter a name
name-too-long = The name is too long
name-not-allowed = A name cannot contain “/”
left-seconds =
    { $count ->
        [one] { $percent } %, { $count } second left
       *[other] { $percent } %, { $count } seconds left
    }
left-minutes =
    { $count ->
        [one] { $percent } %, { $count } minute left
       *[other] { $percent } %, { $count } minutes left
    }
left-hours =
    { $count ->
        [one] { $percent } %, { $count } hour left
       *[other] { $percent } %, { $count } hours left
    }
left-unknown = { $percent } %
