tasks = Zadania
tasks-about = Pokazuje, czym zajęty jest komputer, i kończy to, co się zawiesiło.

this-computer = Ten komputer
programs = Programy
in-the-background = W tle
desktop = Pulpit
system = System
a-program = Program
services = Usługi
all-processes = Wszystkie procesy
sorted-by = Sortowanie według
does-not-answer = Nie odpowiada

processor = Procesor
memory = Pamięć
graphics = Grafika
disk = Dysk
percent = { $share }%
a-second = { $amount }/s
cores-count =
    { $count ->
        [one] { $count } rdzeń
        [few] { $count } rdzenie
       *[other] { $count } rdzeni
    }
each-core = Każdy rdzeń
core-numbered = Rdzeń { $number }
speed = Taktowanie
temperature = Temperatura
power-drawn = Pobór mocy
available = Dostępna
in-swap = W swapie
reading = Odczyt
writing = Zapis
is-asleep = Uśpiona
memory-of-the-card = Własna pamięć
drawing = 3D
video = Wideo
computing = Obliczenia
copying = Kopiowanie
gigahertz = { $number } GHz
degrees = { $degrees } °C
watts = { $number } W
go-to = Przejdź do { $program }
command = Polecenie
copy-the-command = Kopiuj polecenie
of-the-whole = z { $whole }
of-the-whole-and-swapped = z { $whole }, { $swapped } w swapie
used-of = { $used } z { $whole }
free = { $size } wolne
received = Odebrane
sent = Wysłane
used = Użyte
on-for = Włączony od { $time }
days-and-hours = { $days } d { $hours } godz.
hours-and-minutes = { $hours } godz. { $minutes } min
only-minutes = { $minutes } min
one-minute = 1 min
five-minutes = 5 min
one-hour = 1 godz.
ago = { $time } temu
now = Teraz
smaller = Zmniejsz
using-the-most-now = Teraz zużywają najwięcej
memory-nearly-full = Pamięć jest prawie pełna
uses-the-most = Najwięcej zużywa { $program }. Zamknij, aby zwolnić miejsce.
show = Pokaż

windows = Okna
processes = Procesy
windows-count =
    { $count ->
        [one] { $count } okno
        [few] { $count } okna
       *[other] { $count } okien
    }
processes-count =
    { $count ->
        [one] { $count } proces
        [few] { $count } procesy
       *[other] { $count } procesów
    }
threads-count =
    { $count ->
        [one] { $count } wątek
        [few] { $count } wątki
       *[other] { $count } wątków
    }
since = od { $time }
on-desktop = Pulpit { $number }
on-all-desktops = Wszystkie pulpity
hung-title = { $program } nie odpowiada
hung-body = Niezapisana praca przepadnie, jeśli zakończysz program.
wait = Czekaj
end-it = Zakończ
end = Zakończ
end-title = Zakończyć { $program }?
end-body = Zatrzyma się natychmiast. Niezapisana praca przepadnie.
has-ended = Zakończono { $program } · { $size } znów wolne
not-allowed = { $program } należy do systemu i nie można tego zmienić
not-yet-ended = { $program } jeszcze się nie zakończył. Czeka na dysk lub system.

process = Proces
number = PID
person = Użytkownik
priority = Priorytet
real-time = Czas rzecz.
high = Wysoki
normal = Normalny
low = Niski
lowest = Najniższy
you = ty
paused = wstrzymany
thread = Wątek
state = Stan
thread-runs = Działa
thread-waits = Czeka
thread-waits-for-a-drive = Czeka na dysk
thread-paused = Wstrzymany
thread-ended = Zakończony
pause = Wstrzymaj
go-on = Wznów
is-copied = Skopiowano
search-processes = Szukaj procesów
name-number-or-command = Nazwa, PID lub polecenie

services-about = Co działa dla ciebie bez okna
no-services = systemd nie działa tu dla ciebie, więc nie ma usług do pokazania.
stopped-count =
    { $count ->
        [one] { $count } zatrzymana
        [few] { $count } zatrzymane
       *[other] { $count } zatrzymanych
    }
has-stopped = Usługa { $service } nieoczekiwanie się zatrzymała
starts-with-the-session = startuje z sesją
start-with-the-session = Uruchamiaj z sesją
start = Uruchom
restart = Uruchom ponownie
show-log = Pokaż dziennik
more = Więcej
your-services = Twoje
system-services = Systemowe
system-services-about = To, co komputer robi dla wszystkich. Zmiana wymaga hasła.
start-with-the-computer = Uruchamiaj z komputerem
starts-with-the-computer = uruchamia się z komputerem
log-is-empty-about-the-system = Dziennik systemu widzą administratorzy. Jeśli nim nie jesteś, nic się tu nie pojawi.
end-system-body = Należy do systemu albo do kogoś innego. To, co na tym polega, może przestać działać. Potrzebne będzie hasło.
password-did-not-allow = Hasło na to nie pozwoliło
no-helper = Nie udało się, bo pomocnik VDE nie odpowiedział
too-many-at-once = { $program } ma zbyt wiele procesów, by zakończyć je naraz
is-needed = Usługi { $service } nie można tu zmienić, bo komputer jej potrzebuje
not-turned = Nie udało się zmienić usługi { $service }
search-the-log = Przeszukaj dziennik
copy-what-is-shown = Kopiuj to, co widać
log-is-empty = W dzienniku nie ma jeszcze nic
log-is-empty-about = To, co zapisuje usługa, pojawia się tu na bieżąco.
no-line-matches = Żaden wiersz nie pasuje
log-not-read = Nie udało się odczytać dziennika
log-needs-journalctl = Nie udało się odczytać dziennika: journalctl się nie uruchomił.
log-stopped = Dziennik nie jest już śledzony: journalctl przestał działać.
nothing-found = Nic nie znaleziono
