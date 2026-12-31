app-name = Archiv
app-about = Öffnet, entpackt und erstellt Archive

unpack = Entpacken
unpack-all = Alle entpacken
unpack-chosen =
    { $count ->
        [one] { $count } Datei entpacken
       *[other] { $count } Dateien entpacken
    }
look-inside = Reinschauen
change = Ändern
to = Nach
show-in-files = In Dateien zeigen
pack = Packen
open-archive = Archiv öffnen
back-to-card = Zurück zur Übersicht

facts-packed-unpacked =
    { $count ->
        [one] { $count } Datei · { $packed } gepackt · { $unpacked } entpackt
       *[other] { $count } Dateien · { $packed } gepackt · { $unpacked } entpackt
    }
facts-saved =
    { $count ->
        [one] { $count } Datei · { $packed } gepackt · { $unpacked } entpackt · { $share } % gespart
       *[other] { $count } Dateien · { $packed } gepackt · { $unpacked } entpackt · { $share } % gespart
    }
facts-unpacked =
    { $count ->
        [one] { $count } Datei · { $unpacked } entpackt
       *[other] { $count } Dateien · { $unpacked } entpackt
    }
facts-reading =
    { $count ->
        [one] Liest · bisher { $count } Datei
       *[other] Liest · bisher { $count } Dateien
    }
facts-locked = Gesperrtes { $kind }-Archiv · { $size }
facts-kind = { $kind }-Archiv · { $size }

one-folder = Ein Ordner, { $name }
one-file = Eine Datei, { $name }
many-files-one-folder =
    { $count ->
        [one] { $count } Datei, kommt in einen neuen Ordner
       *[other] { $count } Dateien, kommen in einen neuen Ordner
    }
empty-archive = Dieses Archiv ist leer

kind-photos =
    { $count ->
        [one] { $count } Foto
       *[other] { $count } Fotos
    }
kind-films =
    { $count ->
        [one] { $count } Film
       *[other] { $count } Filme
    }
kind-music =
    { $count ->
        [one] { $count } Audiodatei
       *[other] { $count } Audiodateien
    }
kind-documents =
    { $count ->
        [one] { $count } Dokument
       *[other] { $count } Dokumente
    }
kind-other =
    { $count ->
        [one] { $count } weitere Datei
       *[other] { $count } weitere Dateien
    }

new-folder-in = Neuer Ordner in { $folder } · { $free } frei
into-folder = In { $folder } · { $free } frei
move-afterwards = Archiv danach in den Papierkorb legen
move-archive-to-bin = Archiv in den Papierkorb
move-to-bin = In den Papierkorb

warn-loose-title =
    { $count ->
        [one] { $count } lose Datei
       *[other] { $count } lose Dateien
    }
warn-loose-about = Sie bleiben zusammen in einem neuen Ordner
warn-grows-title = Wächst um das { $times }-Fache
warn-grows-about = { $unpacked } aus { $packed }, und { $free } sind frei
warn-programs-title =
    { $count ->
        [one] { $count } Programm enthalten
       *[other] { $count } Programme enthalten
    }
warn-programs-about = { $names }. Beim Entpacken wird nichts gestartet
program-chip = Programm

locked-title = Mit Passwort gesperrt
locked-names-hidden = Die Namen bleiben verborgen, bis du es öffnest
locked-files-only = Die Dateien öffnen sich mit dem Passwort
password-placeholder = Passwort
password-wrong = Dieses Passwort stimmt nicht.

unpacking-title = { $name } wird entpackt
packing-title = { $name } wird gepackt
testing-title = { $name } wird geprüft
editing-title = { $name } wird geändert
progress-of = { $done } von { $whole }
progress-of-left = { $done } von { $whole } · { $left }
left-seconds =
    { $count ->
        [one] noch etwa { $count } Sekunde
       *[other] noch etwa { $count } Sekunden
    }
left-minutes =
    { $count ->
        [one] noch etwa { $count } Minute
       *[other] noch etwa { $count } Minuten
    }
left-moment = noch einen Augenblick

unpacked-title = Entpackt
unpacked-undo = Entpackt · Rückgängig
unpacked-summary =
    { $count ->
        [one] { $name } in { $folder } · { $count } Datei
       *[other] { $name } in { $folder } · { $count } Dateien
    }
packed-title = Gepackt
packed-summary = { $name } in { $folder } · { $size }
drag-where-you-want = Zieh ihn dorthin, wo du ihn haben willst

damaged-title = Dieses Archiv ist beschädigt
damaged-about = Sein Ende fehlt, wie bei einem abgebrochenen Download. Hol es dir noch einmal.
unsafe-title = Dieses Archiv wird nicht entpackt
unsafe-about = Einer der Namen führt aus dem Ordner heraus. Es wurde nichts geschrieben.
no-room-title = Nicht genug Platz
no-room-about = Es ist nicht genug Platz. { $needed } werden gebraucht und { $free } sind frei.
rar-title = RAR-Archive können noch nicht geöffnet werden.
rar-about = Zum Entpacken von RAR-Archiven brauchst du ein anderes Programm.
not-archive-title = Diese Datei ist kein Archiv
not-archive-about = Ihr Inhalt passt zu keinem Archivformat, das VDE liest.
unknown-method-title = Dieses Archiv nutzt ein unbekanntes Verfahren
unknown-method-about = VDE kann die Packweise dieser Dateien nicht lesen.

tested-title = Nichts ist beschädigt
tested-about =
    { $count ->
        [one] Alle { $count } Datei wurde bis zum Ende gelesen
       *[other] Alle { $count } Dateien wurden bis zum Ende gelesen
    }

nothing-open-title = Kein Archiv geöffnet
nothing-open-about = Zieh eins hierher zum Reinschauen oder Dateien zum Packen.

new-archive = Neues Archiv
new-sources-one =
    { $count ->
        [one] { $first } · { $count } Datei · { $size }
       *[other] { $first } · { $count } Dateien · { $size }
    }
new-sources-many =
    { $count ->
        [one] { $first } und { $more-count } weitere · { $count } Datei · { $size }
       *[other] { $first } und { $more-count } weitere · { $count } Dateien · { $size }
    }
kind-label = Art
kind-zip-about = Öffnet sich auf jedem Computer.
kind-seven-about = Kleiner als ZIP. Nicht jeder Computer öffnet es.
kind-tar-gz-about = Üblich unter Linux. Behält Rechte und Verknüpfungen.
kind-tar-xz-about = Am kleinsten, dauert beim Packen länger.
squeeze-label = Packen
squeeze-fast = Schnell
squeeze-normal = Normal
squeeze-small = Klein
squeeze-media-hint = Fotos und Filme werden kaum kleiner.
save-in = Speichern in
password-label = Passwort

search-placeholder = Im Archiv suchen
column-name = Name
column-size = Größe
chosen-summary =
    { $count ->
        [one] { $count } gewählt · { $size }
       *[other] { $count } gewählt · { $size }
    }
drag-hint = Zieh eine Datei heraus, um nur diese zu nehmen
search-empty-title = Keine Treffer
search-empty-about = Versuch einen anderen Teil des Namens.

menu-add-files = Dateien hinzufügen …
menu-new-folder = Neuer Ordner …
menu-test = Auf Schäden prüfen
menu-new-archive = Neues Archiv …
menu-show-in-folder = Im Ordner zeigen
menu-open = Öffnen
menu-preview = Vorschau
menu-unpack-here = Hier entpacken
menu-unpack-to = Entpacken nach …
menu-copy-path = Pfad kopieren
menu-rename = Umbenennen …
menu-delete = Aus dem Archiv entfernen

dialog-new-folder = Neuer Ordner
dialog-rename = Umbenennen
dialog-create = Erstellen
dialog-keep-going = Weiterlaufen lassen
dialog-stop-and-close = Stoppen und schließen
dialog-close-title = Arbeit läuft noch
dialog-close-about = Wenn du das Fenster schließt, läuft die Arbeit in der Leiste weiter.

preview-loading = Vorschau wird geladen …
preview-unavailable = Keine Vorschau für diese Datei.
preview-open = Öffnen

settings-group = Archiv
settings-open-how = Archive öffnen
settings-open-how-about = Leg fest, ob Archive zuerst nach dem Entpacken fragen oder direkt hineinschauen
settings-ask = Zum Entpacken fragen
settings-inside = Reinschauen
settings-bin-about = Das Archiv nach dem Entpacken in den Papierkorb legen

choose-archive-title = Archiv öffnen
choose-folder-title = Ordner wählen
choose-files-title = Dateien zum Archiv hinzufügen
filter-archives = Archive

status-copied-path = Pfad kopiert
status-binned = In den Papierkorb gelegt
status-undone = Archiv wiederhergestellt
status-added = Zum Archiv hinzugefügt
status-removed = Aus dem Archiv entfernt
status-renamed = Im Archiv umbenannt
status-folder-made = Ordner hinzugefügt
status-open-failed = { $name } konnte nicht geöffnet werden
status-name-taken = Im Archiv gibt es bereits etwas mit dem Namen { $name }
status-program-not-opened = Programme werden nicht aus einem Archiv heraus gestartet: { $name }
status-edit-failed = Das Archiv konnte nicht geändert werden
status-bin-failed = Das Archiv konnte nicht in den Papierkorb gelegt werden
status-undo-failed = Das Archiv konnte nicht wiederhergestellt werden
left-out =
    { $count ->
        [one] { $count } Element wurde ausgelassen, etwa ein Verweis nach außen
       *[other] { $count } Elemente wurden ausgelassen, etwa Verweise nach außen
    }
