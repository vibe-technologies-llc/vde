app-name = Archiwum
app-about = Otwiera, rozpakowuje i tworzy archiwa

unpack = Rozpakuj
unpack-all = Rozpakuj wszystko
unpack-chosen =
    { $count ->
        [one] Rozpakuj { $count } plik
        [few] Rozpakuj { $count } pliki
        [many] Rozpakuj { $count } plików
       *[other] Rozpakuj { $count } pliku
    }
look-inside = Zajrzyj do środka
change = Zmień
to = Do
show-in-files = Pokaż w Plikach
pack = Spakuj
open-archive = Otwórz archiwum
back-to-card = Powrót do karty

facts-packed-unpacked =
    { $count ->
        [one] { $count } plik · { $packed } spakowane · { $unpacked } rozpakowane
        [few] { $count } pliki · { $packed } spakowane · { $unpacked } rozpakowane
        [many] { $count } plików · { $packed } spakowane · { $unpacked } rozpakowane
       *[other] { $count } pliku · { $packed } spakowane · { $unpacked } rozpakowane
    }
facts-saved =
    { $count ->
        [one] { $count } plik · { $packed } spakowane · { $unpacked } rozpakowane · { $share }% mniej
        [few] { $count } pliki · { $packed } spakowane · { $unpacked } rozpakowane · { $share }% mniej
        [many] { $count } plików · { $packed } spakowane · { $unpacked } rozpakowane · { $share }% mniej
       *[other] { $count } pliku · { $packed } spakowane · { $unpacked } rozpakowane · { $share }% mniej
    }
facts-unpacked =
    { $count ->
        [one] { $count } plik · { $unpacked } rozpakowane
        [few] { $count } pliki · { $unpacked } rozpakowane
        [many] { $count } plików · { $unpacked } rozpakowane
       *[other] { $count } pliku · { $unpacked } rozpakowane
    }
facts-reading =
    { $count ->
        [one] Wczytywanie · na razie { $count } plik
        [few] Wczytywanie · na razie { $count } pliki
        [many] Wczytywanie · na razie { $count } plików
       *[other] Wczytywanie · na razie { $count } pliku
    }
facts-locked = Zablokowane archiwum { $kind } · { $size }
facts-kind = Archiwum { $kind } · { $size }

one-folder = Jeden folder, { $name }
one-file = Jeden plik, { $name }
many-files-one-folder =
    { $count ->
        [one] { $count } plik w jednym nowym folderze
        [few] { $count } pliki w jednym nowym folderze
        [many] { $count } plików w jednym nowym folderze
       *[other] { $count } pliku w jednym nowym folderze
    }
empty-archive = To archiwum jest puste

kind-photos =
    { $count ->
        [one] { $count } zdjęcie
        [few] { $count } zdjęcia
        [many] { $count } zdjęć
       *[other] { $count } zdjęcia
    }
kind-films =
    { $count ->
        [one] { $count } film
        [few] { $count } filmy
        [many] { $count } filmów
       *[other] { $count } filmu
    }
kind-music =
    { $count ->
        [one] { $count } plik dźwiękowy
        [few] { $count } pliki dźwiękowe
        [many] { $count } plików dźwiękowych
       *[other] { $count } pliku dźwiękowego
    }
kind-documents =
    { $count ->
        [one] { $count } dokument
        [few] { $count } dokumenty
        [many] { $count } dokumentów
       *[other] { $count } dokumentu
    }
kind-other =
    { $count ->
        [one] { $count } inny plik
        [few] { $count } inne pliki
        [many] { $count } innych plików
       *[other] { $count } innego pliku
    }

new-folder-in = Nowy folder w { $folder } · { $free } wolne
into-folder = Do { $folder } · { $free } wolne
move-afterwards = Przenieś archiwum do kosza po rozpakowaniu
move-archive-to-bin = Przenieś archiwum do kosza
move-to-bin = Przenieś do kosza

warn-loose-title =
    { $count ->
        [one] { $count } luźny plik
        [few] { $count } luźne pliki
        [many] { $count } luźnych plików
       *[other] { $count } luźnego pliku
    }
warn-loose-about = Zostaną razem w jednym nowym folderze
warn-grows-title = Rośnie { $times } razy
warn-grows-about = { $unpacked } z { $packed }, a wolne jest { $free }
warn-programs-title =
    { $count ->
        [one] { $count } program w środku
        [few] { $count } programy w środku
        [many] { $count } programów w środku
       *[other] { $count } programu w środku
    }
warn-programs-about = { $names }. Rozpakowanie ich nie uruchamia
program-chip = Program

locked-title = Zablokowane hasłem
locked-names-hidden = Nazwy są ukryte do czasu otwarcia
locked-files-only = Pliki otwierają się po podaniu hasła
password-placeholder = Hasło
password-wrong = To hasło jest nieprawidłowe.

unpacking-title = Rozpakowywanie { $name }
packing-title = Pakowanie { $name }
testing-title = Sprawdzanie { $name }
editing-title = Aktualizowanie { $name }
progress-of = { $done } z { $whole }
progress-of-left = { $done } z { $whole } · { $left }
left-seconds =
    { $count ->
        [one] zostało około { $count } sekundy
        [few] zostały około { $count } sekundy
        [many] zostało około { $count } sekund
       *[other] zostało około { $count } sekundy
    }
left-minutes =
    { $count ->
        [one] została około { $count } minuta
        [few] zostały około { $count } minuty
        [many] zostało około { $count } minut
       *[other] zostało około { $count } minuty
    }
left-moment = jeszcze chwilę

unpacked-title = Rozpakowano
unpacked-undo = Rozpakowano · Cofnij
unpacked-summary =
    { $count ->
        [one] { $name } w { $folder } · { $count } plik
        [few] { $name } w { $folder } · { $count } pliki
        [many] { $name } w { $folder } · { $count } plików
       *[other] { $name } w { $folder } · { $count } pliku
    }
packed-title = Spakowano
packed-summary = { $name } w { $folder } · { $size }
drag-where-you-want = Przeciągnij w wybrane miejsce

damaged-title = To archiwum jest uszkodzone
damaged-about = Brakuje jego końca, jak przy przerwanym pobieraniu. Pobierz je ponownie.
unsafe-title = To archiwum nie zostanie rozpakowane
unsafe-about = Jedna z nazw prowadzi poza folder. Nic nie zostało zapisane.
no-room-title = Za mało miejsca
no-room-about = Za mało miejsca. Potrzeba { $needed }, a wolne jest { $free }.
rar-title = Archiwów RAR nie można jeszcze otwierać.
rar-about = Do rozpakowania archiwów RAR potrzebny jest inny program.
not-archive-title = Ten plik nie jest archiwum
not-archive-about = Zawartość nie pasuje do żadnego formatu obsługiwanego przez VDE.
unknown-method-title = Nieznany sposób pakowania
unknown-method-about = VDE nie potrafi odczytać sposobu spakowania tych plików.

tested-title = Nic nie jest uszkodzone
tested-about =
    { $count ->
        [one] Przeczytano { $count } plik do samego końca
        [few] Przeczytano wszystkie { $count } pliki do końca
        [many] Przeczytano wszystkie { $count } plików do końca
       *[other] Przeczytano { $count } pliku do końca
    }

nothing-open-title = Żadne archiwum nie jest otwarte
nothing-open-about = Upuść tutaj archiwum, aby zajrzeć do środka, lub pliki, aby je spakować.

new-archive = Nowe archiwum
new-sources-one =
    { $count ->
        [one] { $first } · { $count } plik · { $size }
        [few] { $first } · { $count } pliki · { $size }
        [many] { $first } · { $count } plików · { $size }
       *[other] { $first } · { $count } pliku · { $size }
    }
new-sources-many =
    { $count ->
        [one] { $first } i jeszcze { $more-count } · { $count } plik · { $size }
        [few] { $first } i jeszcze { $more-count } · { $count } pliki · { $size }
        [many] { $first } i jeszcze { $more-count } · { $count } plików · { $size }
       *[other] { $first } i jeszcze { $more-count } · { $count } pliku · { $size }
    }
kind-label = Rodzaj
kind-zip-about = Otwiera się na każdym komputerze.
kind-seven-about = Mniejsze niż ZIP. Nie każdy komputer je otworzy.
kind-tar-gz-about = Typowe w Linuksie. Zachowuje uprawnienia i dowiązania.
kind-tar-xz-about = Najmniejsze, ale wolniejsze przy pakowaniu.
squeeze-label = Kompresja
squeeze-fast = Szybka
squeeze-normal = Zwykła
squeeze-small = Mały plik
squeeze-media-hint = Zdjęcia i filmy prawie się nie zmniejszają.
save-in = Zapisz w
password-label = Hasło

search-placeholder = Szukaj w tym archiwum
column-name = Nazwa
column-size = Rozmiar
chosen-summary =
    { $count ->
        [one] Wybrano { $count } · { $size }
        [few] Wybrano { $count } · { $size }
        [many] Wybrano { $count } · { $size }
       *[other] Wybrano { $count } · { $size }
    }
drag-hint = Przeciągnij plik na zewnątrz, aby zabrać tylko ten
search-empty-title = Brak wyników
search-empty-about = Spróbuj innej części nazwy.

menu-add-files = Dodaj pliki…
menu-new-folder = Nowy folder…
menu-test = Sprawdź pod kątem uszkodzeń
menu-new-archive = Nowe archiwum…
menu-show-in-folder = Pokaż w folderze
menu-open = Otwórz
menu-preview = Podgląd
menu-unpack-here = Rozpakuj tutaj
menu-unpack-to = Rozpakuj do…
menu-copy-path = Kopiuj ścieżkę
menu-rename = Zmień nazwę…
menu-delete = Usuń z archiwum

dialog-new-folder = Nowy folder
dialog-rename = Zmień nazwę
dialog-create = Utwórz
dialog-keep-going = Kontynuuj w tle
dialog-stop-and-close = Zatrzymaj i zamknij
dialog-close-title = Praca wciąż trwa
dialog-close-about = Zamknięcie okna przeniesie pracę do panelu.

preview-loading = Wczytywanie podglądu…
preview-unavailable = Brak podglądu dla tego pliku.
preview-open = Otwórz

settings-group = Archiwum
settings-open-how = Otwieranie archiwów
settings-open-how-about = Wybierz, czy archiwum pyta o rozpakowanie, czy od razu pokazuje zawartość
settings-ask = Pytaj o rozpakowanie
settings-inside = Zajrzyj do środka
settings-bin-about = Przenoś archiwum do kosza po zakończeniu rozpakowywania

choose-archive-title = Otwórz archiwum
choose-folder-title = Wybierz folder
choose-files-title = Dodaj pliki do archiwum
filter-archives = Archiwa

status-copied-path = Skopiowano ścieżkę
status-binned = Przeniesiono do kosza
status-undone = Przywrócono archiwum
status-added = Dodano do archiwum
status-removed = Usunięto z archiwum
status-renamed = Zmieniono nazwę w archiwum
status-folder-made = Dodano folder
status-open-failed = Nie udało się otworzyć { $name }
status-name-taken = W archiwum jest już coś o nazwie { $name }
status-program-not-opened = Programy nie są uruchamiane z wnętrza archiwum: { $name }
status-edit-failed = Nie udało się zmienić archiwum
status-bin-failed = Nie udało się przenieść archiwum do kosza
status-undo-failed = Nie udało się przywrócić archiwum
left-out =
    { $count ->
        [one] Pominięto { $count } element, na przykład dowiązanie prowadzące na zewnątrz
        [few] Pominięto { $count } elementy, na przykład dowiązania prowadzące na zewnątrz
        [many] Pominięto { $count } elementów, na przykład dowiązania prowadzące na zewnątrz
       *[other] Pominięto { $count } elementu, na przykład dowiązania prowadzące na zewnątrz
    }
