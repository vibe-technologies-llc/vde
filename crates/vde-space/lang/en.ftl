space = Disk Usage
about-sentence = Shows what takes up space on a drive or in a folder.
home = Home
this-computer = This computer
choose-folder = Choose folder…
choose-folder-title = Choose a folder to analyze
back = Back
up = Up one level
rescan = Refresh
more = More
about = About Disk Usage
go-inside = Open
show-in-files = Show in Files
put-in-bin = Move to trash
counting = Scanning…
scanning-path = Scanning { $path }
finished-summary =
    { $count ->
        [one] { $size } · { $count } item
       *[other] { $size } · { $count } items
    }
free-space = { $size } free
smaller-items =
    { $count ->
        [one] { $count } smaller item
       *[other] { $count } smaller items
    }
unreadable-folders =
    { $count ->
        [one] { $count } folder could not be read
       *[other] { $count } folders could not be read
    }
unreadable-title = Folders that could not be read
empty-title = This folder is empty
empty-about = Nothing takes up space here.
put-in-bin-done = { $name } moved to trash
brought-back = { $name } restored
cannot-bin-read-only = Cannot move to trash: read-only or owned by another user
files-not-started = Could not open Files
appearance = Appearance
stopped-summary =
    { $count ->
        [one] Stopped · { $size } · { $count } item
       *[other] Stopped · { $size } · { $count } items
    }
search-in = Search in { $name }
largest-items = Largest items
all-items = Items
sorted-by = Sort by
by-size = Size
by-name = Name
results = Results
no-results = No results
folders = Folders
drives = Drives
copy-path = Copy path
paths-copied =
    { $count ->
        [one] Path copied
       *[other] { $count } paths copied
    }
select-all = Select all
selected-sum =
    { $count ->
        [one] { $count } selected · { $size }
       *[other] { $count } selected · { $size }
    }
several-in-bin =
    { $count ->
        [one] { $count } item moved to trash
       *[other] { $count } items moved to trash
    }
several-brought-back =
    { $count ->
        [one] { $count } item restored
       *[other] { $count } items restored
    }
row-scanning = scanning…
row-spoken = { $name }, { $size }
rings-spoken = { $name }: { $size } in { $count } items
changed-just-now = Changed just now
changed-hours-ago =
    { $count ->
        [one] Changed { $count } hour ago
       *[other] Changed { $count } hours ago
    }
changed-days-ago =
    { $count ->
        [one] Changed { $count } day ago
       *[other] Changed { $count } days ago
    }
changed-months-ago =
    { $count ->
        [one] Changed { $count } month ago
       *[other] Changed { $count } months ago
    }
changed-years-ago =
    { $count ->
        [one] Changed { $count } year ago
       *[other] Changed { $count } years ago
    }
