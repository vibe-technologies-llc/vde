app-name = Downloads
app-about = Download files, torrents and everything behind a link

all-downloads = All downloads
search-downloads = Search downloads
downloading = Downloading
waiting = Waiting
finished = Finished
failed = Failed
folders = Folders
speed-limits = Speed limits

add = Add
pause = Pause
go-on = Resume
retry = Retry
pause-all = Pause all
go-on-all = Resume all
remove = Remove
remove-from-list = Remove from list
more = More
back = Back
move-to-top = Move to top
copy-link = Copy link
link-copied = Link copied
show-in-folder = Show in folder
show-downloads = Show downloads
details = Details
move-to-trash = Move to trash

size = Size
progress = Progress
speed = Speed
time-left = Time left
by-second = { $amount }/s
percent = { $number } %
part-of = { $part } of { $whole }
seconds = { $seconds } s
minutes = { $minutes } min
hours = { $hours } h
hours-and-minutes = { $hours } h { $minutes } min
days = { $days } d

scheduled = Scheduled
retrying = Retrying
starting = Starting
checking = Checking
sharing = Seeding
paused = Paused
sign-in-needed = Sign-in needed
name-taken = File exists

no-downloads = No downloads
no-downloads-about = Paste a link, or drop a link or torrent here.
nothing-here = Nothing here
no-results = No results
no-link-pasted = There is no link in the clipboard
only-lists-of-files = Only torrent and Metalink files can be added

overview = Overview
servers = Servers
peers = Peers
has = Has
address = Address
program = App
saved-to = saved to { $folder }
saved-to-alone = Saved to { $folder }
downloaded-so-far = Downloaded
shared-so-far = Shared
selected = { $part } selected
all-selected = { $size }, all selected
connected-of = { $connected } of { $known } connected
torrent = Torrent
checksum = Checksum
checked-when-finished = Checked when finished
checksum-matches = Correct
checksum-differs = Wrong, the file is damaged
connections = Connections
not-connected = Not connected

add-download = Add download
add-downloads = Add downloads
add-torrent = Add torrent
paste-a-link = Paste a link
looking = Checking
download = Download
upload = Upload
download-count = Download { $count }
save-to = Save to
choose-folder = Choose folder…
files-count =
    { $count ->
        [one] { $count } file
       *[other] { $count } files
    }
size-selected = { $part } of { $whole } selected
people-sharing =
    { $count ->
        [one] { $count } person is sharing it
       *[other] { $count } people are sharing it
    }

sign-in = Sign in
send-without-encryption = Send without encryption
host-needs-sign-in = { $host } needs a sign-in
password = Password
cookies-from = Cookies from { $browser }
cookies-about = You are signed in the way you are in { $browser }.
user-name = User name
remember = Remember
wrong-password = Wrong user name or password

highest = Highest
one-minute = 1 min
five-minutes = 5 min
one-hour = 1 hour
minute-ago = 1 min ago
five-minutes-ago = 5 min ago
hour-ago = 1 hour ago
now = Now
free = { $size } free
at-once = Downloads at once
schedule = Schedule
unlimited = Unlimited
limited = Limited
monday = Mon
tuesday = Tue
wednesday = Wed
thursday = Thu
friday = Fri
saturday = Sat
sunday = Sun

begin-at-once = Start immediately
begin-at-once-about = New downloads start as soon as it is their turn
stay-awake = Stay awake while downloading
stay-awake-about = The computer does not sleep by itself. The screen may still turn off.
folders-by-kind = Folders by kind
sort-pictures = Pictures
sort-music = Music
sort-videos = Videos
sort-documents = Documents
sort-archives = Archives
sort-programs = Programs
usual-folder = Usual folder
use-the-usual-folder = Use the usual folder
folder-not-made = { $folder } cannot be made. Saved to { $instead } instead.
speed-limit = Speed limit
custom = Custom…
download-limit = Download limit
upload-limit = Upload limit
remove-speed-limit = Remove limit
not-the-same = Different for each download
several-downloads =
    { $count ->
        [one] { $count } download
       *[other] { $count } downloads
    }
megabytes-by-second = { $number } MB/s
notify-when-done = Notifications
notify-when-done-about = When a download is finished or has failed
offer-copied-links = Offer to download copied links
offer-copied-links-about = Shows a notification when you copy a link to a file
connections-by-server = Connections per server
connections-by-server-about = More can be faster, but some servers allow only a few
speed-limits-about = How fast downloads may be, and at which hours
text = Text
other-programs = Other programs
let-programs-add = Let other programs add downloads
let-programs-add-about = For browser extensions and scripts that hand downloads to aria2
listening-on = On. Programs on this computer can connect to port { $port }.
port-taken = Port { $port } is used by another program. Choose another one.
cannot-listen = Other programs cannot connect right now
port = Port
port-about = The one programs connect to on this computer
port-enter = Press Enter to use it
secret = Secret
secret-about = Programs need it to add downloads
secret-copied = Secret copied
new-secret = New secret
new-secret-about = Programs with the old one are turned away
new-secret-made = New secret made
make-new = Make new

remove-one = Remove { $name }?
remove-several =
    { $count ->
        [one] Remove { $count } download?
       *[other] Remove { $count } downloads?
    }
remove-about = What is not finished is deleted.
close-title = Downloads are not finished
close-about = They can go on in the background.
keep-going = Keep downloading
stop-and-close = Stop and close

downloading-count =
    { $count ->
        [one] Downloading { $count } file
       *[other] Downloading { $count } files
    }
downloaded = Downloaded · { $size }
download-failed = Download failed
several-finished =
    { $count ->
        [one] { $count } download finished
       *[other] { $count } downloads finished
    }
several-failed =
    { $count ->
        [one] { $count } download failed
       *[other] { $count } downloads failed
    }
was-downloaded = { $name } was downloaded
was-not-downloaded = { $name } was not downloaded

why-host-not-found = Server not found
why-host-not-found-about = There is no server called { $host }.
why-unreachable = Not reachable
why-unreachable-about = { $host } cannot be reached. Check the connection.
why-refused = Connection refused
why-refused-about = { $host } accepts no connection.
why-lost = Connection lost
why-lost-about = The connection to { $host } broke off.
why-silent = No answer
why-silent-about = { $host } does not answer.
why-not-trusted = Not secure
why-not-trusted-about = { $host } cannot prove that it is the real one.
why-processor = Not supported
why-processor-about = The processor of this computer is too old for it.
why-proxy = Proxy failed
why-proxy-about = The proxy does not let this through.
why-not-there = File not found
why-not-there-about = The file is no longer on the server.
why-not-allowed = Access denied
why-not-allowed-about = The server does not give out this file.
why-busy = Server busy
why-busy-about = The server has too much to do. Try again later.
why-server = Server error
why-server-about = The server has a problem of its own. Try again later.
why-not-encrypted = Not secure
why-not-encrypted-about = The server wants to go on without encryption.
why-redirects = Bad link
why-redirects-about = The link leads nowhere.
why-garbled = Server error
why-garbled-about = The answer of the server cannot be read.
why-changing = File changes
why-changing-about = The file on the server changes all the time.
why-length = Incomplete
why-length-about = The file is not as long as the server said.
why-checksum = Damaged
why-checksum-about = The checksum is wrong, so the file is damaged.
why-piece-checksum-about = A piece of the file has the wrong checksum, so the file is damaged.
why-disk-full = Disk full
why-disk-full-about = There is not enough space on the drive.
why-folder = Folder missing
why-folder-about = { $folder } does not exist.
why-not-writable = Not writable
why-not-writable-about = { $folder } cannot be written to.
why-disk = Drive error
why-disk-about = { $folder } could not be written.
why-nobody = Nobody has it
why-nobody-about = Nobody who shares this torrent was found.
why-torrent-damaged = Damaged torrent
why-torrent-damaged-about = The torrent is damaged and cannot be read.
why-torrent-contradicts-itself-about = The torrent contradicts itself about its files.
why-torrent-too-new = Not supported
why-torrent-too-new-about = This torrent is of a newer kind that cannot be opened yet.
why-not-a-link = Not a link
why-not-a-link-about = This is neither a link nor a torrent.
why-proxy-unsupported = Proxy cannot carry it
why-proxy-unsupported-about = The proxy cannot carry { $scheme }.
why-plain-text = Not encrypted
why-plain-text-about = { $host } has no encryption, so your sign-in was not sent.
why-tls-failed = Encryption failed
why-tls-failed-about = { $host } offered encryption and then failed to start it.
why-is-a-folder = Not a file
why-is-a-folder-about = That address names a folder, not a file.
why-no-ssh = SSH missing
why-no-ssh-about = OpenSSH is not installed on this computer.
why-host-key-changed = Server key changed
why-host-key-changed-about = The host key of { $host } has changed.
why-host-key-not-trusted = Server not trusted
why-host-key-not-trusted-about = The host key of { $host } was not accepted.
why-no-sftp = No SFTP
why-no-sftp-about = { $host } does not offer SFTP.
kept-password = { $host } ({ $user })

providers = Providers
add-provider = Add provider
no-providers = No providers
no-providers-about = Add a service with an API that downloads torrents and links for you.
provider-files = Provider files
provider-not-read = { $name } is not a provider file.
usual-provider = Usual provider
usual-provider-about = Chosen when it takes the link you add
direct = Direct
download-with = Download with
takes-magnets = Magnet links
takes-torrents = torrents
takes-links = links
takes-links-of = links of { $host }
takes-links-of-several =
    { $count ->
        [one] links of { $count } site
       *[other] links of { $count } sites
    }
with-provider = { $name }: { $word }
provider-waiting = waiting
provider-sending = sending
provider-getting-links = getting links
why-provider = Provider error
why-key-refused = API key refused
why-key-missing = API key missing
why-key-missing-about = Enter “{ $label }” in the settings under Providers.
why-keyring-closed = Keyring locked
why-keyring-closed-about = The API key is in the keyring, which stayed locked.
why-provider-gone = Provider removed
why-provider-gone-about = The provider is no longer in the settings.
why-provider-broken = Provider file has an error
why-provider-broken-about = Open it in the settings under Providers to see the line.
why-not-taken = Not supported
why-not-taken-about = { $provider } does not take this link.
why-link-not-safe-about = { $provider } gave a link that is not safe to open.
why-provider-failed-about = { $provider } could not download it.
why-provider-failed-with-word-about = { $provider } could not download it: { $word }
why-too-long = Took too long
why-too-long-about = { $provider } did not finish it in time.
why-nothing-in-it-about = { $provider } has no files for it.
