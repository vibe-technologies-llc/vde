tasks = Tasks
tasks-about = Shows what your computer is busy with, and ends what hangs.

this-computer = This computer
programs = Programs
in-the-background = In the background
desktop = Desktop
system = System
a-program = A program
services = Services
all-processes = All processes
sorted-by = Sorted by
does-not-answer = Does not answer

processor = Processor
memory = Memory
graphics = Graphics
disk = Disk
percent = { $share } %
a-second = { $amount }/s
cores-count =
    { $count ->
        [one] { $count } core
       *[other] { $count } cores
    }
each-core = Each core
core-numbered = Core { $number }
speed = Speed
temperature = Temperature
power-drawn = Power
available = Available
in-swap = In swap
reading = Reading
writing = Writing
is-asleep = Asleep
memory-of-the-card = Its memory
drawing = 3D
video = Video
computing = Computing
copying = Copying
gigahertz = { $number } GHz
degrees = { $degrees } °C
watts = { $number } W
go-to = Go to { $program }
command = Command
copy-the-command = Copy the command
of-the-whole = of { $whole }
of-the-whole-and-swapped = of { $whole }, { $swapped } in swap
used-of = { $used } of { $whole }
free = { $size } free
received = Received
sent = Sent
used = Used
on-for = On for { $time }
days-and-hours = { $days } d { $hours } h
hours-and-minutes = { $hours } h { $minutes } min
only-minutes = { $minutes } min
one-minute = 1 min
five-minutes = 5 min
one-hour = 1 hour
ago = { $time } ago
now = Now
smaller = Make it smaller
using-the-most-now = Using the most now
memory-nearly-full = Memory is nearly full
uses-the-most = { $program } uses the most. Close it to make room.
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
hung-title = { $program } does not answer
hung-body = Work that is not saved is lost if you end it.
wait = Wait
end-it = End it
end = End
end-title = End { $program }?
end-body = It stops at once. Work that is not saved is lost.
has-ended = { $program } ended · { $size } free again
not-allowed = { $program } belongs to the system and may not be changed
not-yet-ended = { $program } has not ended yet. It waits for a drive or the system.

process = Process
number = PID
person = User
priority = Priority
real-time = Real time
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
thread-waits-for-a-drive = Waiting for a drive
thread-paused = Paused
thread-ended = Ended
pause = Pause
go-on = Go on
is-copied = Copied
search-processes = Search processes
name-number-or-command = Name, PID or command

services-about = What works for you without a window
no-services = systemd does not run for you here, so there are no services to show.
stopped-count =
    { $count ->
        [one] { $count } stopped
       *[other] { $count } stopped
    }
has-stopped = { $service } stopped unexpectedly
starts-with-the-session = starts with the session
start-with-the-session = Start with the session
start = Start
restart = Restart
show-log = Show log
more = More
your-services = Yours
system-services = System
system-services-about = What the computer does for everybody. Changing it asks for the password.
start-with-the-computer = Start with the computer
starts-with-the-computer = starts with the computer
log-is-empty-about-the-system = The log of the system is shown to administrators. If you are not one, nothing appears.
end-system-body = It belongs to the system or to somebody else. What relies on it may stop working. You are asked for the password.
password-did-not-allow = The password did not allow this
no-helper = This could not be done, as VDE’s helper did not answer
too-many-at-once = { $program } has too many processes to end at once
is-needed = { $service } cannot be changed here, as the computer needs it
not-turned = { $service } could not be changed
search-the-log = Search the log
copy-what-is-shown = Copy what is shown
log-is-empty = Nothing in the log yet
log-is-empty-about = What the service writes is shown here as it comes.
no-line-matches = No line matches
log-not-read = The log could not be read
log-needs-journalctl = The log could not be read: journalctl did not start.
log-stopped = The log is not followed any more: journalctl stopped.
nothing-found = Nothing found
