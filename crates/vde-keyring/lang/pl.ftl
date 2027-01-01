keyring = Pęk kluczy
keyring-about = Pokazuje, co programy przechowują w pęku kluczy i kto może to czytać.
opened = Otwarty
lock-now = Zablokuj teraz
lock-with-the-screen = Blokuj razem z ekranem
lock-after-resting = Blokuj po bezczynności
rest-never = Nigdy
rest-minutes =
    { $count ->
        [one] { $count } minuta
        [few] { $count } minuty
       *[many] { $count } minut
    }
rest-hours =
    { $count ->
        [one] { $count } godzina
        [few] { $count } godziny
       *[many] { $count } godzin
    }
ask-before-programs-read = Pytaj, zanim programy przeczytają
save-a-copy = Zapisz zablokowaną kopię…
bring-back-a-saved-copy = Przywróć zapisaną kopię…

search-the-keyring = Szukaj w pęku kluczy
programs = Programy
keyrings = Pęki kluczy
new-keyring = Nowy pęk kluczy
lately = Ostatnio
login = Logowanie
until-you-log-out = Do wylogowania
unknown-program = Nieznany program

keeps-things =
    { $count ->
        [one] Przechowuje { $count } wpis
        [few] Przechowuje { $count } wpisy
       *[many] Przechowuje { $count } wpisów
    }
keeps-nothing = Nie przechowuje nic własnego
keeps-nothing-and-may-read =
    { $count ->
        [one] Nie przechowuje nic własnego, a może czytać { $count } wpis
        [few] Nie przechowuje nic własnego, a może czytać { $count } wpisy
       *[many] Nie przechowuje nic własnego, a może czytać { $count } wpisów
    }
what-it-keeps = Co przechowuje
allowed-for-good = Dozwolone na stałe
kept-by-and-allowed = Od programu { $program } · dozwolono { $when }
what-it-may-read = Co może czytać
when-it-wants-to-read = Gdy chce coś przeczytać
ask = Pytaj
always = Zawsze
never = Nigdy
what-the-rules-mean = Pytaj: o to, co zapisały inne. Nigdy: o wszystko.
who-came-for-its-things = Kto sięgał po jego wpisy
nobody-came = Nikt jeszcze po nie nie sięgał
nothing-was-asked = O nic jeszcze nie proszono
nothing-was-asked-about = Tu widać, który program odczytał sekret
read-one = Odczyt: { $program }
asked-for-one = Prośba: { $program }

entry-line = W „{ $ring }” · zmieniono { $changed } · odczytano { $read }
entry-line-unread = W „{ $ring }” · zmieniono { $changed } · nigdy nie odczytano
read-today = Odczytano dziś o { $time }
read-yesterday = Odczytano wczoraj o { $time }
read-at = Odczytano { $when }
not-read-yet = Jeszcze nie odczytano
today-at = dziś o { $time }
yesterday-at = wczoraj o { $time }
day-at = { $day } o { $time }
today-comma = Dziś, { $time }
yesterday-comma = Wczoraj, { $time }
day-comma = { $day }, { $time }

secret = Sekret
show-secret = Pokaż sekret
shown-but-not-told = Widoczne na ekranie, nieprzekazywane innym programom
hide-secret = Ukryj sekret
change = Zmień
copy-secret = Kopiuj sekret
not-text = To nie jest tekst, więc nie można go pokazać ani skopiować.
new-secret = Nowy sekret
will-use-this = { $program } będzie odtąd używać tego.
change-secret = Zmień sekret…
rename-ellipsis = Zmień nazwę…
rename-entry = Zmień nazwę
keep-the-name = Zachowaj nazwę
leave-the-name = Zostaw dawną nazwę
more = Więcej
fold = Zamknij
unfold = Otwórz
also-read-by = Czytają też
allowed-since = od { $when }
take-back = Cofnij
made-by = Utworzone przez { $program } · { $when }
remove = Usuń
move-to = Przenieś do
move-to-another-keyring = Przenieś do innego pęku
chosen-count =
    { $count ->
        [one] Wybrano: { $count }
        [few] Wybrano: { $count }
       *[many] Wybrano: { $count }
    }

secret-copied = Skopiowano sekret
leaves-the-clipboard = Zniknie ze schowka za { $seconds } s
clear-now = Wyczyść teraz
removed-one = Usunięto „{ $name }”
removed-many =
    { $count ->
        [one] Usunięto { $count } wpis
        [few] Usunięto { $count } wpisy
       *[many] Usunięto { $count } wpisów
    }

which-read-what = Który program co czytał i czego mu odmówiono
all = Wszystko
refused = Odmówione
read-by = Odczyt: { $program }
program-asked = Prośba: { $program }
you-said-no = Twoja odpowiedź: nie
set-to-never = Ustawiono „Nigdy”
nothing-refused = Niczego nie odmówiono

the-usual-keyring =
    { $count ->
        [one] Domyślny pęk · { $count } wpis
        [few] Domyślny pęk · { $count } wpisy
       *[many] Domyślny pęk · { $count } wpisów
    }
a-keyring =
    { $count ->
        [one] { $count } wpis
        [few] { $count } wpisy
       *[many] { $count } wpisów
    }
for-every-keyring = Dla każdego pęku
opens-when-you-sign-in = Otwiera się przy logowaniu
with-the-password-of-this-computer = Hasłem tego komputera
when-nothing-was-touched = Gdy przez chwilę nic nie ruszano
a-locked-copy = Zablokowana kopia
a-locked-copy-about = Jeden plik ze wszystkimi pękami, otwierany tylko hasłem
save-ellipsis = Zapisz…
bring-back-ellipsis = Przywróć…
this-keyring = Ten pęk
usual-keyring = Domyślny pęk
programs-keep-new-things-here = Programy zapisują tu nowe wpisy
gone-at-log-out = To, co tu jest, znika po wylogowaniu i nigdy nie jest zapisywane.
remove-keyring = Usuń pęk…
make-it-the-usual-one = Ustaw jako domyślny

found-count =
    { $count ->
        [one] Znaleziono: { $count }
        [few] Znaleziono: { $count }
       *[many] Znaleziono: { $count }
    }
found-in-one = W „{ $ring }”.
found-in-two = W „{ $first }” i „{ $second }”.
found-in-several = W kilku pękach.
nothing-called = Nic o nazwie „{ $query }”
searched-everywhere = Szukano we wszystkich pękach.
clear-search = Wyczyść szukanie

locked-title = Pęk kluczy jest zablokowany
locked-about = Otwórz go hasłem, którym się logujesz.
password = Hasło
locks-both =
    { $count ->
        [one] Blokuje się z ekranem i po { $count } minucie bezczynności.
        [few] Blokuje się z ekranem i po { $count } minutach bezczynności.
       *[many] Blokuje się z ekranem i po { $count } minutach bezczynności.
    }
locks-with-the-screen = Blokuje się razem z ekranem.
locks-after-rest =
    { $count ->
        [one] Blokuje się po { $count } minucie bezczynności.
        [few] Blokuje się po { $count } minutach bezczynności.
       *[many] Blokuje się po { $count } minutach bezczynności.
    }
not-the-password = To nie jest hasło tego komputera.
a-moment = Chwila…
cannot-check = Na tym komputerze nie można sprawdzić hasła.
former-title = Twoje hasło się zmieniło
former-about = Wpisz raz poprzednie. Potem pęk otworzy się nowym.
former-password = Poprzednie hasło
not-the-former-password = To nie jest poprzednie hasło.
start-a-new-keyring = Zacznij nowy pęk
old-one-is-put-aside = Stary zostanie odłożony, nie wyrzucony.

nothing-kept-title = Nic jeszcze nie jest przechowywane
nothing-kept-about = Gdy program zapisze hasło lub klucz, pojawi się on tutaj.
bring-back-a-copy-button = Przywróć zapisaną kopię
open-and-locks-with-the-screen = Pęk kluczy jest otwarty. Blokuje się z ekranem.
open-now = Pęk kluczy jest otwarty.

will-not-open = Nie udało się otworzyć pęku kluczy. Jego plik jest uszkodzony.
bring-back-a-copy = Przywróć kopię
nothing-to-show = Nie ma czego pokazać
file-left-as-it-was = Plik pozostał bez zmian, aby nie stracić nic więcej.

unreachable-title = Pęk kluczy jest nieosiągalny
unreachable-about = Usługa, która go przechowuje, nie odpowiada.
try-again = Spróbuj ponownie
reaching = Szukanie pęku kluczy…

new-keyring-about = Otwiera się hasłem, którym się logujesz.
make-keyring = Utwórz pęk
keyring-name = Nazwa pęku
remove-keyring-title = Usuń pęk
remove-the-keyring = Usunąć pęk „{ $name }”?
remove-the-keyring-about =
    { $count ->
        [one] Wpis w nim przepadnie na dobre. Programy, które go potrzebują, poproszą o ponowne zalogowanie.
        [few] { $count } wpisy w nim przepadną na dobre. Programy, które ich potrzebują, poproszą o ponowne zalogowanie.
       *[many] { $count } wpisów w nim przepadnie na dobre. Programy, które ich potrzebują, poproszą o ponowne zalogowanie.
    }
remove-the-empty-keyring-about = Nic w nim nie ma.
remove-for-good = Usuń na dobre
keep-it = Zachowaj
save-a-copy-title = Zapisz zablokowaną kopię
save-a-copy-about = Kopia otworzy się tylko hasłem, które nadasz jej tutaj.
copy-password = Hasło kopii
once-more = Jeszcze raz
the-passwords-differ = Hasła się różnią.
bring-back-title = Przywróć zapisaną kopię
bring-back-about = Wpisz hasło pliku { $file }.
bring-back = Przywróć
not-the-copy-password = To nie jest hasło tej kopii.
not-a-copy = Ten plik nie jest kopią pęku kluczy.
copy-file-name = Kopia pęku kluczy.vde-keyring
choose-where-to-save = Zapisz zablokowaną kopię
choose-the-copy = Wybierz zapisaną kopię

copy-saved = Kopia została zapisana
copy-not-saved = Nie zapisano kopii: { $why }
brought-back =
    { $count ->
        [one] Przywrócono { $count } wpis
        [few] Przywrócono { $count } wpisy
       *[many] Przywrócono { $count } wpisów
    }
not-brought-back = Nie przywrócono kopii: { $why }
not-done = Nie zrobiono tego: { $why }
the-keyring-is-locked = Pęk kluczy jest zablokowany.
it-is-gone = Już tego nie ma.
not-understood = Nie zrozumiano odpowiedzi pęku kluczy.
no-file-chooser = Nie można wybrać pliku: { $why }

bring-over-from = Przenieś hasła z { $desktop }
bring-over-from-ellipsis = Przenieś hasła z { $desktop }…
bring-over-from-about = Wpisz hasło, którym { $desktop } je chroni. Zwykle to hasło, którym się logujesz. To, co przechowuje { $desktop }, pozostanie bez zmian.
bring-over-without-a-password = { $desktop } przechowuje je bez hasła, więc żadne nie jest potrzebne. To, co przechowuje { $desktop }, pozostanie bez zmian.
keeps-passwords-too = { $desktop } też przechowuje tu hasła
stays-as-it-is = Przenieś je do tego pęku kluczy. Te w { $desktop } pozostaną bez zmian.
bring-over-ellipsis = Przenieś…
bring-over = Przenieś
wallet = Które
not-the-wallet-password = To hasło nie pasuje.
sealed-with-gnupg = Ten portfel jest zablokowany kluczem GnuPG i nie można go tu otworzyć.
wallet-not-read = Nie można tego odczytać: { $why }
found-in-the-wallet =
    { $count ->
        [0] Nic tu nie ma.
        [one] Jest tu { $count } wpis.
        [few] Są tu { $count } wpisy.
       *[many] Jest tu { $count } wpisów.
    }
there-already =
    { $count ->
        [one] { $count } jest już w twoim pęku kluczy i pozostanie bez zmian.
        [few] { $count } są już w twoim pęku kluczy i pozostaną bez zmian.
       *[many] { $count } jest już w twoim pęku kluczy i pozostanie bez zmian.
    }
would-come-over =
    { $count ->
        [one] { $count } zostanie przeniesiony.
        [few] { $count } zostaną przeniesione.
       *[many] { $count } zostanie przeniesionych.
    }
asked-when-a-program-reads-them = Zobaczysz pytanie, gdy program po raz pierwszy zechce odczytać któryś z nich.
comes-over = Przenoszenie…
came-over =
    { $count ->
        [one] Przeniesiono { $count } wpis
        [few] Przeniesiono { $count } wpisy
       *[many] Przeniesiono { $count } wpisów
    }
not-come-over = Nic nie przeniesiono: { $why }
