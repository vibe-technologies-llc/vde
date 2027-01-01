keyring = Schlüsselbund
keyring-about = Zeigt, was Programme im Schlüsselbund aufbewahren und wer es lesen darf.
opened = Offen
lock-now = Jetzt sperren
lock-with-the-screen = Mit dem Bildschirm sperren
lock-after-resting = Nach Ruhe sperren
rest-never = Nie
rest-minutes =
    { $count ->
        [one] { $count } Minute
       *[other] { $count } Minuten
    }
rest-hours =
    { $count ->
        [one] { $count } Stunde
       *[other] { $count } Stunden
    }
ask-before-programs-read = Fragen, bevor Programme lesen
save-a-copy = Gesperrte Kopie speichern…
bring-back-a-saved-copy = Gespeicherte Kopie zurückholen…

search-the-keyring = Durchsuchen
programs = Programme
keyrings = Schlüsselbünde
new-keyring = Neuer Schlüsselbund
lately = Zuletzt
login = Anmeldung
until-you-log-out = Bis zum Abmelden
unknown-program = Unbekanntes Programm

keeps-things =
    { $count ->
        [one] Bewahrt { $count } Eintrag auf
       *[other] Bewahrt { $count } Einträge auf
    }
keeps-nothing = Bewahrt selbst nichts auf
keeps-nothing-and-may-read =
    { $count ->
        [one] Bewahrt selbst nichts auf und durfte { $count } Eintrag lesen
       *[other] Bewahrt selbst nichts auf und durfte { $count } Einträge lesen
    }
what-it-keeps = Was es aufbewahrt
allowed-for-good = Dauerhaft erlaubt
kept-by-and-allowed = Von { $program } · erlaubt { $when }
what-it-may-read = Was es lesen darf
when-it-wants-to-read = Wenn es etwas lesen will
ask = Fragen
always = Immer
never = Nie
what-the-rules-mean = Fragen: bei dem, was andere anlegten. Nie: bei allem.
who-came-for-its-things = Wer seine Einträge wollte
nobody-came = Noch hat niemand danach gefragt
nothing-was-asked = Noch wurde nichts angefragt
nothing-was-asked-about = Hier steht, welches Programm ein Geheimnis gelesen hat
read-one = { $program } las einen
asked-for-one = { $program } wollte einen

entry-line = In { $ring } · geändert { $changed } · gelesen { $read }
entry-line-unread = In { $ring } · geändert { $changed } · nie gelesen
read-today = Heute um { $time } gelesen
read-yesterday = Gestern um { $time } gelesen
read-at = Gelesen { $when }
not-read-yet = Noch nicht gelesen
today-at = heute um { $time }
yesterday-at = gestern um { $time }
day-at = { $day } um { $time }
today-comma = Heute, { $time }
yesterday-comma = Gestern, { $time }
day-comma = { $day }, { $time }

secret = Geheimnis
show-secret = Geheimnis zeigen
shown-but-not-told = Auf dem Bildschirm zu sehen, anderen Programmen nicht gesagt
hide-secret = Geheimnis verbergen
change = Ändern
copy-secret = Geheimnis kopieren
not-text = Das ist kein Text und kann nicht gezeigt oder kopiert werden.
new-secret = Neues Geheimnis
will-use-this = { $program } verwendet von nun an dieses.
change-secret = Geheimnis ändern…
rename-ellipsis = Umbenennen…
rename-entry = Umbenennen
keep-the-name = Namen übernehmen
leave-the-name = Namen nicht ändern
more = Mehr
fold = Schließen
unfold = Öffnen
also-read-by = Auch gelesen von
allowed-since = seit { $when }
take-back = Zurücknehmen
made-by = Von { $program } angelegt am { $when }
remove = Entfernen
move-to = Verschieben nach
move-to-another-keyring = In anderen Schlüsselbund verschieben
chosen-count =
    { $count ->
        [one] { $count } ausgewählt
       *[other] { $count } ausgewählt
    }

secret-copied = Geheimnis kopiert
leaves-the-clipboard = Verlässt die Zwischenablage in { $seconds } s
clear-now = Jetzt leeren
removed-one = „{ $name }“ entfernt
removed-many =
    { $count ->
        [one] { $count } Eintrag entfernt
       *[other] { $count } Einträge entfernt
    }

which-read-what = Welches Programm was las und was abgelehnt wurde
all = Alle
refused = Abgelehnt
read-by = Gelesen von { $program }
program-asked = { $program } fragte
you-said-no = Du hast Nein gesagt
set-to-never = Auf „Nie“ gestellt
nothing-refused = Nichts wurde abgelehnt

the-usual-keyring =
    { $count ->
        [one] Standard-Schlüsselbund · { $count } Eintrag
       *[other] Standard-Schlüsselbund · { $count } Einträge
    }
a-keyring =
    { $count ->
        [one] { $count } Eintrag
       *[other] { $count } Einträge
    }
for-every-keyring = Für alle Schlüsselbünde
opens-when-you-sign-in = Öffnet sich beim Anmelden
with-the-password-of-this-computer = Mit dem Passwort dieses Computers
when-nothing-was-touched = Wenn eine Weile nichts berührt wurde
a-locked-copy = Gesperrte Kopie
a-locked-copy-about = Eine Datei mit allen Schlüsselbünden, die sich nur mit einem Passwort öffnet
save-ellipsis = Speichern…
bring-back-ellipsis = Zurückholen…
this-keyring = Dieser Schlüsselbund
usual-keyring = Standard-Schlüsselbund
programs-keep-new-things-here = Programme legen Neues hier ab
gone-at-log-out = Was hier liegt, ist nach dem Abmelden fort und wird nie gespeichert.
remove-keyring = Schlüsselbund entfernen…
make-it-the-usual-one = Als Standard festlegen

found-count =
    { $count ->
        [one] { $count } gefunden
       *[other] { $count } gefunden
    }
found-in-one = In { $ring }.
found-in-two = In { $first } und { $second }.
found-in-several = In mehreren Schlüsselbünden.
nothing-called = Nichts namens „{ $query }“
searched-everywhere = In allen Schlüsselbünden gesucht.
clear-search = Suche leeren

locked-title = Der Schlüsselbund ist gesperrt
locked-about = Öffne ihn mit deinem Anmeldepasswort.
password = Passwort
locks-both =
    { $count ->
        [one] Er sperrt mit dem Bildschirm und nach { $count } Minute Ruhe.
       *[other] Er sperrt mit dem Bildschirm und nach { $count } Minuten Ruhe.
    }
locks-with-the-screen = Er sperrt mit dem Bildschirm.
locks-after-rest =
    { $count ->
        [one] Er sperrt nach { $count } Minute Ruhe.
       *[other] Er sperrt nach { $count } Minuten Ruhe.
    }
not-the-password = Das ist nicht das Passwort dieses Computers.
a-moment = Einen Moment…
cannot-check = Das Passwort kann auf diesem Computer nicht geprüft werden.
former-title = Dein Passwort wurde geändert
former-about = Gib das frühere einmal ein. Danach öffnet sich der Schlüsselbund mit dem neuen.
former-password = Früheres Passwort
not-the-former-password = Das ist nicht das frühere Passwort.
start-a-new-keyring = Neuen Schlüsselbund beginnen
old-one-is-put-aside = Der alte wird beiseitegelegt, nicht weggeworfen.

nothing-kept-title = Noch ist nichts aufbewahrt
nothing-kept-about = Wenn ein Programm ein Passwort oder einen Schlüssel aufbewahrt, erscheint es hier.
bring-back-a-copy-button = Gespeicherte Kopie zurückholen
open-and-locks-with-the-screen = Der Schlüsselbund ist offen. Er sperrt mit dem Bildschirm.
open-now = Der Schlüsselbund ist offen.

will-not-open = Der Schlüsselbund konnte nicht geöffnet werden. Seine Datei ist beschädigt.
bring-back-a-copy = Kopie zurückholen
nothing-to-show = Nichts zu zeigen
file-left-as-it-was = Die Datei blieb, wie sie war, damit nicht noch mehr verloren geht.

unreachable-title = Der Schlüsselbund ist nicht erreichbar
unreachable-about = Der Dienst, der ihn hütet, antwortet nicht.
try-again = Erneut versuchen
reaching = Schlüsselbund wird gesucht…

new-keyring-about = Er öffnet sich mit deinem Anmeldepasswort.
make-keyring = Schlüsselbund anlegen
keyring-name = Name des Schlüsselbunds
remove-keyring-title = Schlüsselbund entfernen
remove-the-keyring = Schlüsselbund „{ $name }“ entfernen?
remove-the-keyring-about =
    { $count ->
        [one] Der Eintrag darin ist für immer fort. Programme, die ihn brauchen, bitten dich, dich neu anzumelden.
       *[other] Die { $count } Einträge darin sind für immer fort. Programme, die sie brauchen, bitten dich, dich neu anzumelden.
    }
remove-the-empty-keyring-about = Er ist leer.
remove-for-good = Endgültig entfernen
keep-it = Behalten
save-a-copy-title = Gesperrte Kopie speichern
save-a-copy-about = Die Kopie öffnet sich nur mit dem Passwort, das du ihr hier gibst.
copy-password = Passwort für die Kopie
once-more = Noch einmal
the-passwords-differ = Die beiden Passwörter sind verschieden.
bring-back-title = Gespeicherte Kopie zurückholen
bring-back-about = Gib das Passwort von { $file } ein.
bring-back = Zurückholen
not-the-copy-password = Das ist nicht das Passwort dieser Kopie.
not-a-copy = Diese Datei ist keine Kopie eines Schlüsselbunds.
copy-file-name = Schlüsselbund-Kopie.vde-keyring
choose-where-to-save = Gesperrte Kopie speichern
choose-the-copy = Gespeicherte Kopie wählen

copy-saved = Die Kopie ist gespeichert
copy-not-saved = Die Kopie wurde nicht gespeichert: { $why }
brought-back =
    { $count ->
        [one] { $count } Eintrag wurde zurückgeholt
       *[other] { $count } Einträge wurden zurückgeholt
    }
not-brought-back = Die Kopie wurde nicht zurückgeholt: { $why }
not-done = Das wurde nicht getan: { $why }
the-keyring-is-locked = Der Schlüsselbund ist gesperrt.
it-is-gone = Es ist nicht mehr da.
not-understood = Die Antwort des Schlüsselbunds wurde nicht verstanden.
no-file-chooser = Es kann keine Datei gewählt werden: { $why }

bring-over-from = Passwörter von { $desktop } holen
bring-over-from-ellipsis = Passwörter von { $desktop } holen…
bring-over-from-about = Gib das Passwort ein, unter dem { $desktop } sie aufbewahrt. Meist ist es das, mit dem du dich anmeldest. Was { $desktop } aufbewahrt, bleibt, wie es ist.
bring-over-without-a-password = { $desktop } bewahrt diese ohne Passwort auf, darum brauchst du keins. Was { $desktop } aufbewahrt, bleibt, wie es ist.
keeps-passwords-too = Auch { $desktop } bewahrt hier Passwörter auf
stays-as-it-is = Hol sie in diesen Schlüsselbund. Die von { $desktop } bleiben, wie sie sind.
bring-over-ellipsis = Übernehmen…
bring-over = Übernehmen
wallet = Welche
not-the-wallet-password = Dieses Passwort öffnet es nicht.
sealed-with-gnupg = Diese Brieftasche ist mit einem GnuPG-Schlüssel gesperrt und lässt sich hier nicht öffnen.
wallet-not-read = Es lässt sich nicht lesen: { $why }
found-in-the-wallet =
    { $count ->
        [0] Darin ist nichts.
        [one] Darin ist { $count } Eintrag.
       *[other] Darin sind { $count } Einträge.
    }
there-already =
    { $count ->
        [one] { $count } ist schon in deinem Schlüsselbund und bleibt, wie er ist.
       *[other] { $count } sind schon in deinem Schlüsselbund und bleiben, wie sie sind.
    }
would-come-over =
    { $count ->
        [one] { $count } wird übernommen.
       *[other] { $count } werden übernommen.
    }
asked-when-a-program-reads-them = Du wirst gefragt, wenn ein Programm zum ersten Mal einen davon lesen will.
comes-over = Wird übernommen…
came-over =
    { $count ->
        [one] { $count } Eintrag wurde übernommen
       *[other] { $count } Einträge wurden übernommen
    }
not-come-over = Es wurde nichts übernommen: { $why }
