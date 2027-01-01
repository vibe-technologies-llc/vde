tasks = Aufgaben
tasks-about = Zeigt, womit dein Computer beschäftigt ist, und beendet, was hängt.

this-computer = Dieser Computer
programs = Programme
in-the-background = Im Hintergrund
desktop = Arbeitsfläche
system = System
a-program = Ein Programm
services = Dienste
all-processes = Alle Prozesse
sorted-by = Sortiert nach
does-not-answer = Antwortet nicht

processor = Prozessor
memory = Speicher
graphics = Grafik
disk = Laufwerk
percent = { $share } %
a-second = { $amount }/s
cores-count =
    { $count ->
        [one] { $count } Kern
       *[other] { $count } Kerne
    }
each-core = Jeder Kern
core-numbered = Kern { $number }
speed = Takt
temperature = Temperatur
power-drawn = Verbrauch
available = Verfügbar
in-swap = Im Swap
reading = Liest
writing = Schreibt
is-asleep = Schläft
memory-of-the-card = Eigener Speicher
drawing = 3D
video = Video
computing = Berechnen
copying = Kopieren
gigahertz = { $number } GHz
degrees = { $degrees } °C
watts = { $number } W
go-to = Zu { $program }
command = Befehl
copy-the-command = Befehl kopieren
of-the-whole = von { $whole }
of-the-whole-and-swapped = von { $whole }, { $swapped } im Swap
used-of = { $used } von { $whole }
free = { $size } frei
received = Empfangen
sent = Gesendet
used = Benutzt
on-for = Seit { $time } an
days-and-hours = { $days } Tg. { $hours } Std.
hours-and-minutes = { $hours } Std. { $minutes } Min.
only-minutes = { $minutes } Min.
one-minute = 1 Min.
five-minutes = 5 Min.
one-hour = 1 Std.
ago = vor { $time }
now = Jetzt
smaller = Verkleinern
using-the-most-now = Nutzen gerade am meisten
memory-nearly-full = Der Speicher ist fast voll
uses-the-most = { $program } nutzt am meisten. Schließ es, um Platz zu schaffen.
show = Zeigen

windows = Fenster
processes = Prozesse
windows-count =
    { $count ->
        [one] { $count } Fenster
       *[other] { $count } Fenster
    }
processes-count =
    { $count ->
        [one] { $count } Prozess
       *[other] { $count } Prozesse
    }
threads-count =
    { $count ->
        [one] { $count } Thread
       *[other] { $count } Threads
    }
since = seit { $time }
on-desktop = Arbeitsfläche { $number }
on-all-desktops = Alle Arbeitsflächen
hung-title = { $program } antwortet nicht
hung-body = Nicht Gespeichertes geht verloren, wenn du es beendest.
wait = Warten
end-it = Beenden
end = Beenden
end-title = { $program } beenden?
end-body = Es hört sofort auf. Nicht Gespeichertes geht verloren.
has-ended = { $program } beendet · { $size } wieder frei
not-allowed = { $program } gehört dem System und darf nicht geändert werden
not-yet-ended = { $program } ist noch nicht beendet. Es wartet auf ein Laufwerk oder das System.

process = Prozess
number = PID
person = Nutzer
priority = Priorität
real-time = Echtzeit
high = Hoch
normal = Normal
low = Niedrig
lowest = Niedrigste
you = du
paused = angehalten
thread = Thread
state = Zustand
thread-runs = Läuft
thread-waits = Wartet
thread-waits-for-a-drive = Wartet auf Laufwerk
thread-paused = Angehalten
thread-ended = Beendet
pause = Anhalten
go-on = Fortsetzen
is-copied = Kopiert
search-processes = Prozesse suchen
name-number-or-command = Name, PID oder Befehl

services-about = Was ohne Fenster für dich arbeitet
no-services = systemd läuft hier nicht für dich, darum gibt es keine Dienste zu zeigen.
stopped-count =
    { $count ->
        [one] { $count } ausgefallen
       *[other] { $count } ausgefallen
    }
has-stopped = { $service } hat unerwartet aufgehört
starts-with-the-session = startet mit der Sitzung
start-with-the-session = Mit der Sitzung starten
start = Starten
restart = Neu starten
show-log = Protokoll zeigen
more = Mehr
your-services = Eigene
system-services = System
system-services-about = Was der Computer für alle tut. Zum Ändern wird das Passwort verlangt.
start-with-the-computer = Mit dem Computer starten
starts-with-the-computer = startet mit dem Computer
log-is-empty-about-the-system = Das Protokoll des Systems sehen Administratoren. Wer keiner ist, sieht hier nichts.
end-system-body = Es gehört dem System oder jemand anderem. Was darauf angewiesen ist, funktioniert dann vielleicht nicht mehr. Du wirst nach dem Passwort gefragt.
password-did-not-allow = Das Passwort hat das nicht erlaubt
no-helper = Das ging nicht, weil der Helfer von VDE nicht geantwortet hat
too-many-at-once = { $program } hat zu viele Prozesse, um sie auf einmal zu beenden
is-needed = { $service } lässt sich hier nicht ändern, weil der Computer ihn braucht
not-turned = { $service } konnte nicht geändert werden
search-the-log = Protokoll durchsuchen
copy-what-is-shown = Angezeigtes kopieren
log-is-empty = Noch nichts im Protokoll
log-is-empty-about = Was der Dienst schreibt, erscheint hier, sobald es kommt.
no-line-matches = Keine Zeile passt
log-not-read = Das Protokoll konnte nicht gelesen werden
log-needs-journalctl = Das Protokoll konnte nicht gelesen werden: journalctl ist nicht gestartet.
log-stopped = Das Protokoll wird nicht mehr verfolgt: journalctl hat aufgehört.
nothing-found = Nichts gefunden
