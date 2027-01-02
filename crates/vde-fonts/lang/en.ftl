fonts = Fonts
fonts-about = Browse, inspect, and install fonts on this computer.
install-fonts-ellipsis = Install fonts…
sample-placeholder = Type your own words
default-sample = Harbour lights at 21:45
every-font-shows-this-text = Every font shows this text
size-label = Sample size
all-fonts = All fonts
installed-by-you = Installed by you
turned-off = Turned off
duplicates = Duplicates
duplicates-subtitle = Apps may show either one
kind-heading = Kind
show-only = Show only
language-label = Language
features-label = Features
variable-fonts = Variable fonts
any = Any
search-fonts = Search fonts
pin-to-top = Pin to top
unpin = Unpin
collapse = Collapse
tab-styles = Styles
tab-letters = Letters
tab-features = Features
tab-details = Details
reset = Reset
more-axes =
    { $count ->
        [one] 1 more axis
       *[other] { $count } more axes
    }
fewer-axes = Fewer axes
no-axes-or-features = This font has no variable axes or optional features.
no-features = This font has no optional OpenType features.
copy-code = Copy code
search-letters =
    { $count ->
        [one] Search 1 letter
       *[other] Search { $count } letters
    }
no-letters-found = No letters match “{ $query }”.
letter-hint-sub = U+{ $code } · Click to copy
copied-letter = Copied “{ $letter }” (U+{ $code })
copied-letter-code = Copied U+{ $code }
designer = Designer
version = Version
in-documents = In documents
embed-installable = May be embedded
embed-editable = May be embedded and edited
embed-preview-print = Preview and print only
embed-restricted = May not be embedded
languages = Languages
installed-for = Installed for
only-me = Only me
only-me-since = Only me, since { $date }
everyone = Everyone
file = File
available-in-apps = Available in apps
available-in-apps-about = Turned off, it stays installed but no app offers it
turned-off-by-other = Turned off by another fontconfig rule and cannot be changed here.
cannot-disable-interface = Used by VDE for its own text and cannot be turned off.
cannot-remove-interface = Used by VDE for its own text and cannot be removed.
preview-unavailable = Preview cannot be drawn for this font
read-the-license = Read the license
open-designer-site = Open maker’s website
license-heading = License
license-unknown = Custom license
license-sil-ofl-summary = Free to use anywhere, in print and on the web too. It may be changed and passed on, but not sold by itself.
license-apache-summary = Free to use, change and share, including in commercial work, while keeping the notice.
license-mit-summary = Free to use, change and share anywhere, while keeping the copyright notice.
license-ubuntu-summary = Free to use, change and share under the Ubuntu Font License.
license-gpl-summary = Free to use, change and share under the GPL with the font exception for documents.
license-vera-summary = Free to use, change and share under the Bitstream Vera license.
style-count =
    { $count ->
        [one] 1 style
       *[other] { $count } styles
    }
variable = Variable
without-all-letters = Without all of these letters
missing-letter-shown = { $letters } is shown as a box
missing-letters-shown = { $letters } are shown as boxes
missing-many-shown = Missing letters are shown as boxes
no-results = No results
no-font-called = No font is called “{ $query }”.
no-kind-font-called = No { $kind } font is called “{ $query }”.
no-fonts-match-filters = No installed font matches these filters.
no-turned-off = No turned-off fonts
no-turned-off-about = Fonts you turn off appear here.
no-user-fonts = No fonts installed by you
no-user-fonts-about = Install font files or ZIP archives to add them here.
no-duplicates = No duplicates
no-duplicates-about = Every installed font appears only once.
same-version-twice = Same version twice
two-versions = Two versions
multiple-versions = Multiple versions
version-number = Version { $version }
in-use = In use
in-use-installed-by-you = In use, installed by you
installed-by-you-date = Installed by you, { $date }
installed-for-everyone = Installed for everyone
part-of-system = Part of the system, cannot be removed
show-all-kinds = Show all kinds
clear-filters = Clear filters
install-dialog-title = Install fonts
install-summary =
    { $font-count ->
        [one] 1 font inside, { $chosen } will be installed
       *[other] { $font-count } fonts inside, { $chosen } will be installed
    }
install-for-only-me = Only for you
install-for-everyone = For everyone
install-action =
    { $count ->
        [one] Install 1 font
       *[other] Install { $count } fonts
    }
install-new = New
install-replaces = Version { $incoming } replaces { $installed }
install-already-installed = Already installed
install-damaged = Damaged, cannot be installed
install-unsupported = This font format cannot be installed here
install-too-large = The file is too large to install
install-replace = Replace
install-keep-both = Keep both
install-skip = Skip
install-done =
    { $count ->
        [one] Installed 1 font
       *[other] Installed { $count } fonts
    }
install-partial =
    { $failed-count ->
        [one] Installed { $installed-count }, 1 could not be installed
       *[other] Installed { $installed-count }, { $failed-count } could not be installed
    }
install-partial-one = Installed { $installed-count }. Could not install { $name }: { $reason }
install-partial-many = Installed { $installed-count }, { $failed-count } could not be installed. { $name }: { $reason }
install-failed-one = Could not install { $name }: { $reason }
install-failed-system = Could not install fonts for everyone: { $reason }
install-none-chosen = Nothing was installed
inspect-failed = Could not read { $name }: { $reason }
load-failed = Could not load installed fonts.
disable-failed = Could not change whether { $name } is available: { $reason }
remove-failed = Could not remove { $name }: { $reason }
restore-failed = Could not restore { $name }: { $reason }
reason-unreadable = The file could not be read.
reason-unwritable = The font folder could not be written to.
reason-not-a-font = The file is not a supported font.
reason-no-fonts-in-archive = The archive holds no font files.
reason-archive-too-large = The archive is too large to inspect.
reason-too-many-entries = The archive holds too many files.
reason-already-exists = A font file with that name is already there.
reason-trash-failed = The old file could not be moved to the trash.
reason-config-unread = Fontconfig does not read your personal configuration folder.
reason-system-font = Installed with the system and cannot be removed here.
reason-unsafe-name = The font file name cannot be used safely.
reason-not-allowed = You do not have permission to change fonts for everyone.
reason-no-helper = The system helper could not be started.
reason-link-in-the-way = A symbolic link stands in the way.
reason-not-found = The font file could not be found.
reason-too-many-files = Too many font files were chosen at once.
reason-total-too-large = The chosen font files are too large together.
choose-fonts = Choose fonts to install
font-files = Font files and ZIP archives
remove = Remove
remove-font = Remove…
move-to-trash = Move to trash
remove-system-about = Installed with the system and cannot be removed here.
remove-question = Remove { $name }?
remove-about-collection = Its files will be moved to the trash. This also removes { $others }, which share the same font collection file.
remove-confirm = Move to trash
removed-notice = Moved { $name } to the trash
restored-notice = Restored { $name }
remove-system-question-about = Its files will be removed for everyone on this computer. Apps that already opened it keep using it until they restart.
remove-system-question-about-collection = Its files will be removed for everyone on this computer. This also removes { $others }, which share the same font collection file.
remove-system-confirm = Remove
removed-system-notice = Removed { $name }
show-in-files = Show in Files
copy-name = Copy name
turn-off-font = Turn off
turn-on-font = Turn on
link-blocked = Only http and https links can be opened.
text-heading = Text
close = Close
