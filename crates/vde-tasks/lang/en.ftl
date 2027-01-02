tasks = Tasks
tasks-about = Shows running apps, performance and services.

this-computer = This computer
programs = Apps
in-the-background = Background processes
desktop = Desktop
system = System
a-program = Unknown app
services = Services
all-processes = All processes
sorted-by = Sort by
does-not-answer = Not responding

processor = CPU
memory = Memory
graphics = GPU
disk = Disk
percent = { $share } %
a-second = { $amount }/s
cores-count =
    { $count ->
        [one] { $count } core
       *[other] { $count } cores
    }
each-core = Show each core
core-numbered = Core { $number }
speed = Speed
temperature = Temperature
power-drawn = Power
available = Available
in-swap = Swap
reading = Read
writing = Write
is-asleep = Sleeping
memory-of-the-card = GPU memory
drawing = 3D
video = Video
computing = Compute
copying = Copy
gigahertz = { $number } GHz
degrees = { $degrees } °C
watts = { $number } W
go-to = Switch to { $program }
command = Command
copy-the-command = Copy command
of-the-whole = of { $whole }
of-the-whole-and-swapped = of { $whole }, { $swapped } in swap
used-of = { $used } of { $whole }
free = { $size } free
received = Received
sent = Sent
network-of-apps = Network usage by app
network-of-apps-about = Measured only while it is shown. Traffic within this computer is not counted.
network-of-apps-not-measured = Network usage by app could not be measured
used = Used
on-for = Uptime: { $time }
days-and-hours = { $days } d { $hours } h
hours-and-minutes = { $hours } h { $minutes } min
only-minutes = { $minutes } min
one-minute = 1 min
five-minutes = 5 min
one-hour = 1 hour
ago = { $time } ago
now = Now
smaller = Compact view
using-the-most-now = Highest usage
memory-nearly-full = Memory is almost full
uses-the-most = { $program } uses the most memory. Close it to free some up.
show = Show

windows = Windows
processes = Processes
windows-count =
    { $count ->
        [one] { $count } window
       *[other] { $count } windows
    }
processes-count =
    { $count ->
        [one] { $count } process
       *[other] { $count } processes
    }
threads-count =
    { $count ->
        [one] { $count } thread
       *[other] { $count } threads
    }
since = since { $time }
on-desktop = Desktop { $number }
on-all-desktops = All desktops
hung-title = { $program } is not responding
hung-body = Unsaved work will be lost if you end it.
wait = Wait
end-it = End task
end = End task
end-title = End { $program }?
end-body = The app closes immediately. Unsaved work will be lost.
has-ended = { $program } ended · { $size } freed
not-allowed = { $program } belongs to the system and cannot be changed
not-yet-ended = { $program } has not ended yet. It is waiting for a drive or the system.

process = Process
number = PID
person = User
priority = Priority
real-time = Real-time
high = High
normal = Normal
low = Low
lowest = Lowest
you = you
paused = paused
thread = Thread
state = State
thread-runs = Running
thread-waits = Waiting
thread-waits-for-a-drive = Waiting for disk
thread-paused = Paused
thread-ended = Ended
pause = Pause
go-on = Resume
is-copied = Copied
search-processes = Search processes
name-number-or-command = Name, PID or command

services-about = Background services
no-services = systemd user services are not available.
stopped-count =
    { $count ->
        [one] { $count } stopped
       *[other] { $count } stopped
    }
has-stopped = { $service } stopped unexpectedly
starts-with-the-session = starts at login
start-with-the-session = Start at login
start = Start
restart = Restart
show-log = Show log
more = More
your-services = User
system-services = System
system-services-about = Services for all users. Changes need your password.
services-of-others = Other users
services-of-others-about = Running services of other users who are signed in. Changes need an administrator password.
no-services-of-others = No other users are signed in
is-signed-out = This user is no longer signed in
start-with-the-computer = Start at boot
starts-with-the-computer = starts at boot
log-is-empty-about-the-system = Only administrators can see the system log.
end-system-body = This process belongs to the system or another user. Ending it can make the system unstable. You will be asked for your password.
password-did-not-allow = Authentication failed
no-helper = VDE’s helper is not responding
too-many-at-once = { $program } has too many processes to end at once
is-needed = { $service } is required by the system and cannot be changed
not-turned = { $service } could not be changed
search-the-log = Search log
copy-what-is-shown = Copy log
log-is-empty = Log is empty
log-is-empty-about = New log entries appear here.
no-line-matches = No results
log-not-read = The log could not be read
log-needs-journalctl = The log could not be read: journalctl could not be started.
log-stopped = The log is no longer updated: journalctl stopped.
nothing-found = No results
