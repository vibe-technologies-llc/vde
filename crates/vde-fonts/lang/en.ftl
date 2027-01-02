fonts = Fonts
install-ellipsis = Install…
sample-placeholder = Type your own words
default-sample = Boats leave at dawn, 05:48
size-label = Sample size
all-kinds = All kinds
any-language = Any language
any-feature = Any feature
feature-variable = Variable
search-fonts = Search fonts
compare-with-this = Compare with this
stays-here = Stays here
unpin = Stop comparing
more-actions = More actions
collapse = Collapse
tab-try = Try
tab-letters = Letters
tab-about = About
axes = Axes
reset = Reset
more-axes =
    { $count ->
        [one] 1 more axis
       *[other] { $count } more axes
    }
fewer-axes = Fewer axes
features = Features
ready-styles = Ready styles
no-axes-or-features = This font has no variable axes or optional features.
copy-code = Copy code
search-letters =
    { $count ->
        [one] Search 1 letter
       *[other] Search { $count } letters
    }
no-letters-found = No letters match “{ $query }”.
letter-code-and-block = U+{ $code } · { $block }
made-by = Made by
version = Version
installed-for = Installed for
only-me = Only me
only-me-since = Only me, since { $date }
everyone = Everyone
file = File
scripts = Scripts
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
turned-off = Turned off
has-no-letters = Has no letters for these words
fonts-without-letters =
    { $count ->
        [one] 1 font without these letters
       *[other] { $count } fonts without these letters
    }
no-results = No results
no-font-called = No font is called “{ $query }”.
no-kind-font-called = No { $kind } font is called “{ $query }”.
no-fonts-match-filters = No installed font matches these filters.
show-all-kinds = Show all kinds
clear-filters = Clear filters
footer-all =
    { $count ->
        [one] 1 font
       *[other] { $count } fonts
    }
footer-with-off =
    { $count ->
        [one] 1 font, { $off-count } turned off
       *[other] { $count } fonts, { $off-count } turned off
    }
footer-matching =
    { $total-count ->
        [one] { $have-count } of 1 font has these letters
       *[other] { $have-count } of { $total-count } fonts have these letters
    }
install-title =
    { $count ->
        [one] Install 1 font
       *[other] Install { $count } fonts
    }
install-from = From { $name }
install-for = Install for
install-action =
    { $count ->
        [one] Install 1
       *[other] Install { $count }
    }
install-new = New
install-same-version = Already installed as { $version }
install-other-version = Already installed as { $installed }, this is { $incoming }
install-already-installed = Already installed
install-broken = The file is broken and is left out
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
remove-font = Remove…
remove-system-about = Installed with the system and cannot be removed here.
remove-question = Remove { $name }?
remove-about = Its files will be moved to the trash. Apps that already opened it keep using it until they restart.
remove-about-collection = Its files will be moved to the trash. This also removes { $others }, which share the same font collection file.
remove-confirm = Move to trash
removed-notice = Moved { $name } to the trash
remove-system-question-about = Its files will be removed for everyone on this computer. Apps that already opened it keep using it until they restart.
remove-system-question-about-collection = Its files will be removed for everyone on this computer. This also removes { $others }, which share the same font collection file.
remove-system-confirm = Remove
removed-system-notice = Removed { $name }
show-in-folder = Show in folder
copy-family-name = Copy family name
turn-off-font = Turn off
turn-on-font = Turn on
loading-fonts = Loading fonts…
link-blocked = Only http and https links can be opened.
close = Close
